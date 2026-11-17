//! The engine's script functions (dev/plan.md, workstream 3), by their numbers in script.ldf. The
//! compiler pushes every parameter, the defaults too, so a command's argument count is its
//! declaration's; a call with another count is an error, not a guess.
//!
//! Here so far: printing, conversions, strings, local variables, objects by tag and their
//! fields, `Random`, and events. Each family is added as the scripts in reach call it.

use crate::scripting::commands::{
    ADD_COMMAND,
    ADJUST_FOLLOWER_APPROVAL,
    BEGIN_TRAINING_STEP,
    CHAR_GEN_CLEAR_ABILITY_LIST,
    DELAY_EVENT,
    DEPRECATED_EXECUTE_SCRIPT,
    DISPLAY_FLOATY_MESSAGE,
    // The arguments a command takes, by its declaration in script.ldf: None for one not here.
    // ApplyEffectOnObject's command id: InitializeCommands registers its handler 0x0065CA20 with the PUSH at 0x00678962, whose
    // immediate (0x00678963) is the id.
    EFFECT_AREA_OF_EFFECT,
    ENGINE_APPLY_EFFECT_ON_OBJECT,
    EVENT as EVENT_COMMAND,
    FLOAT_TO_INT,
    FLOAT_TO_STRING,
    // GetEventInteger's command id, from script.ldf (handler ScriptCommand::GETEVENTINTEGER 0x00650740; registered by the PUSH at 0x00675C4B, its immediate at 0x00675C4C).
    GET_AREA,
    GET_CREATURES_IN_MELEE_RING,
    GET_CURRENT_EVENT,
    GET_EVENT_CREATOR,
    GET_EVENT_FLOAT,
    GET_EVENT_INTEGER,
    // GetEventObject's command id: the PUSH at 0x00675C97, immediate at 0x00675C98, registers handler 0x00650990.
    GET_EVENT_OBJECT,
    GET_EVENT_STRING,
    GET_EVENT_TARGET,
    GET_EVENT_TYPE,
    GET_ITEM_IN_EQUIP_SLOT,
    GET_ITEMS_IN_INVENTORY,
    GET_LOCAL_EVENT,
    GET_LOCAL_FLOAT,
    GET_LOCAL_INT,
    GET_LOCAL_OBJECT,
    GET_LOCAL_STRING,
    GET_M2DA_FLOAT,
    GET_M2DA_INT,
    GET_M2DA_RESOURCE,
    GET_M2DA_ROW_ID_FROM_ROW_INDEX,
    GET_M2DA_ROWS,
    GET_M2DA_STRING,
    GET_MODULE,
    GET_OBJECT_ACTIVE,
    GET_OBJECT_BY_TAG,
    GET_OBJECT_TYPE,
    GET_OBJECTS_IN_AREA,
    GET_PARTY_PLOT_FLAG,
    GET_REMAINING_COOLDOWN,
    GET_RES_REF,
    GET_STRING_LENGTH,
    GET_TAG,
    GET_TEAM,
    HANDLE_EVENT,
    HIGHLIGHT_GUI_ELEMENT,
    INT_TO_FLOAT,
    INT_TO_STRING,
    IS_EVENT_VALID,
    IS_OBJECT_VALID,
    IS_PACKAGE_LOADED,
    PLAY_SOUND_SET,
    PRINT_FLOAT,
    PRINT_INTEGER,
    PRINT_OBJECT,
    // PrintToLogWindow's command id, from script.ldf (handler ScriptCommand::PRINTTOLOGWINDOW 0x0064E370; registered by the PUSH at 0x00675357, its immediate at 0x00675358).
    PRINT_STRING,
    PRINT_TO_LOG,
    PRINT_TO_LOG_AND_FLUSH,
    PRINT_TO_LOG_WINDOW,
    PRINT_VECTOR,
    PROBE,
    RANDOM,
    // SendGameEventRunDatabase's command id, from script.ldf (handler ScriptCommand::SENDGAMEEVENTTORUNDB 0x0064E4E0; registered by the PUSH at 0x00675396, its immediate at 0x00675397).
    // SetAbilityResult's command id: the PUSH at 0x006781B1, immediate at 0x006781B2, registers handler 0x0065E050.
    REMOVE_ITEM,
    REMOVE_ITEMS_BY_TAG,
    REQUEST_TARGET,
    SEND_GAME_EVENT_RUN_DATABASE,
    SET_ABILITY_RESULT,
    SET_CAN_LEVEL_UP,
    SET_COOLDOWN,
    SET_DEATH_HINT,
    SET_EVENT_CREATOR,
    SET_EVENT_FLOAT,
    SET_EVENT_INTEGER,
    SET_EVENT_OBJECT,
    SET_EVENT_STRING,
    SET_EVENT_TYPE,
    SET_FACING_OBJECT,
    SET_LOAD_HINT,
    SET_LOCAL_EVENT,
    SET_LOCAL_FLOAT,
    SET_LOCAL_INT,
    SET_LOCAL_OBJECT,
    SET_LOCAL_STRING,
    SET_PARTY_PLOT_FLAG,
    SET_PLOT_ACTION_COOLDOWN,
    SET_QUICKSLOT,
    SET_WORLD_MAP_LOCATION_STATUS,
    SHOW_AREA_UNLOCKED_NOTIFICATION,
    SHOW_START_MENU,
    SIGNAL_EVENT,
    SPAWN_BODY_BAG,
    STRING_TO_INT,
    WORLD_MAP_START_TRAVELLING,
};
use std::sync::Arc;

use crate::scripting::events::{EventData, Queued, Scripts, run_event};
use crate::scripting::machine::{Host, Machine};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// The type byte of an event's handle: ENGINE_STRUCTURE_0 (script.ldf), 0x10 and up as NWN's.
const EVENT: u8 = 0x10;

/// `bNoPermDeath` of the script's `CreateObject` when none is wanted: its handler (0x00669550) keeps only a non-zero one.
pub const NO_PERM_DEATH_CLEAR: i32 = 0;

/// The script functions over a world, for one script run on behalf of the machine's caller
/// (`OBJECT_SELF`).
pub struct Functions<'a> {
    pub world: &'a mut World,
    /// What the printing functions wrote, in order.
    pub log: Vec<String>,
    /// The event the script is handling (`GetCurrentEvent`).
    pub event: Option<EventData>,
    /// Where `HandleEvent` finds the scripts it runs.
    pub scripts: Option<&'a mut dyn Scripts>,
    /// The game's data tables, for `GetM2DA*`.
    pub data: Option<&'a dyn crate::world::game::Data>,
}

impl<'a> Functions<'a> {
    pub fn new(world: &'a mut World) -> Self {
        Self {
            world,
            log: Vec::new(),
            event: None,
            scripts: None,
            data: None,
        }
    }

    /// An event's handle, kept in the world.
    /// Runs a script on an event at once, for `caller` (HandleEvent, HandleEvent_String): the
    /// script by its name as given, the loader (0x00A2DC10) appending ".ncs" and `Resources::Find` (0x004D5BA0) lower-casing
    /// it in ASCII and stripping nothing (DAOLib dev/FILES.md, "A name asked of `Resources::Find`", read 2026-10-29 by
    /// lib-agent-2): a name with an extension misses ("x.ncs" is asked as "x.ncs.ncs"), so the commands that cut one
    /// (HandleEvent, SetEventScript) cut it before. Empty runs nothing.
    ///
    /// A script the install does not have runs nothing and the caller goes on (#232: Denerim's
    /// `denar_core` hands its events to `zz_denar_core`, which ships nowhere). The exe's delivery
    /// 0x006985F0 calls `CVirtualMachine::RunScript` (0x00A31E70) and does not read its result:
    /// its loader 0x00A2DC10 finds no `<name>.ncs` (`Resources::Find` 0x004D5BA0), RunScript runs
    /// nothing, and the delivery goes on to its listeners; HANDLEEVENT (0x006586D0) and
    /// HandleEvent_String (0x006588E0) then return 0 (`XOR EAX,EAX` at 0x006588BF and 0x00658A77), so the calling
    /// script carries on. The loader's miss writes nothing a player sees (the strings it formats
    /// are dropped); the line logged here is Paragon's, for the logs.
    pub(crate) fn handle_event(&mut self, caller: u32, e: EventData, name: &str) -> Result<(), String> {
        if name.is_empty() {
            return Ok(());
        }
        let scripts = self
            .scripts
            .as_deref_mut()
            .ok_or("HandleEvent with no scripts to run")?;
        let Some(script) = scripts.load(name) else {
            self.log
                .push(format!("no script {name} for event {} of {caller}", e.kind));
            return Ok(());
        };
        let mut inner = Functions {
            world: &mut *self.world,
            log: Vec::new(),
            event: None,
            scripts: Some(scripts),
            data: self.data,
        };
        let result = run_event(&mut inner, &script, caller, e);
        self.log.append(&mut inner.log);
        result.map_err(|e| format!("in {e}"))
    }

    /// Runs an event at once on an object, as the engine's `CCObject::RunEventScript` (0x00698960)
    /// does (APPLY_EFFECT, REMOVE_EFFECT, COMMAND_PENDING): not queued, the object its OBJECT_SELF,
    /// the script engineevents.gda names for the type (rules_core for these), else the object's
    /// (events::event_script); then delivered as `deliver` says. No script runs nothing.
    pub fn run_on_object(&mut self, object: u32, e: EventData) -> Result<(), String> {
        self.run_on_object_with(object, e, None)
    }

    /// [`Self::run_on_object`] with the event's own script (`own`, the wstring at the event's +0x2C), which
    /// `RunEventScript` (0x00698960) runs where engineevents.gda names none and before the object's own.
    ///
    /// An area or the module is no `CCObject`: an event run at once on one reaches `CCArea::EventHandler` (0x0067F180) or
    /// `CCModule::EventHandler` (0x005FF850), which run the receiver's own script whatever engineevents.gda or the event
    /// names, with no gate, no target set and no listeners ([`Self::hand_on`]).
    fn run_on_object_with(&mut self, object: u32, e: EventData, own: Option<&str>) -> Result<(), String> {
        if let Some(receiver) = self.world.get(object)
            && matches!(receiver.kind, ObjectType::Area | ObjectType::Module)
        {
            let name = receiver.script.clone();
            return self.hand_on(object, e, &name);
        }
        let name = crate::scripting::events::event_script(self.world, self.data, object, e.kind, own);
        self.deliver(object, e, &name)
    }

    /// `CCObject::RunEventScript` (0x00698960) as the orders call it: `Orders::OrderReceived` (0x007F6370), `Orders::UseObject`'s
    /// PLACEABLE_ONCLICK (0x007F6550) and `QueueCommand`'s PLAYER_COMMAND_ADDED (0x0073CD10) run their event at once on the
    /// object's script ([`Self::run_on_object`]), a failure logged. A world driven with no script runner (the core's tests) has
    /// the event delivered by the dispatcher, due now.
    pub fn run_event_script(&mut self, object: u32, e: EventData) {
        self.run_event_script_with(object, e, None);
    }

    /// [`Self::run_event_script`] for an event that carries its own script (`own`, the event's +0x2C; none or empty for
    /// none), as `AIMaster::DeliverNow` (0x0064AD80) hands it on: the script run in place of the object's own.
    pub fn run_event_script_with(&mut self, object: u32, e: EventData, own: Option<&str>) {
        let own = own.filter(|s| !s.is_empty());
        // An object with no event handler (the party, a world map, a pin: `AIMaster::ProcessEvent` 0x0064A8C0 finds no
        // `CCObject` behind it nor an area or module type, 0x0064A95C..0x0064A9BF) has the event freed, nothing run.
        if self.world.get(object).is_some_and(|o| !o.kind.has_script_state()) {
            return;
        }
        if self.scripts.is_none() {
            let at = self.world.now;
            self.world.queue_to(
                object,
                Queued {
                    at,
                    event: e,
                    script: own.map(str::to_owned),
                },
            );
            return;
        }
        let kind = e.kind;
        if let Err(error) = self.run_on_object_with(object, e, own) {
            self.log.push(format!("event {kind} on {object}: {error}"));
        }
    }

    /// An event delivered at once to an object with a script, as the engine's 0x006985F0 does
    /// (DAOLib dev/script_commands/events.md): nothing for an object not there, a type it has
    /// switched off (`EnablevEvent`) or no script; the target set to the object where the event
    /// names none; the script run; then each listener of the object's events of the type told, as
    /// `events::dispatch` tells them.
    pub(crate) fn deliver(&mut self, object: u32, mut e: EventData, name: &str) -> Result<(), String> {
        if self.world.get(object).is_none()
            || crate::scripting::events::gated(self.world, object, e.kind)
            || name.is_empty()
        {
            return Ok(());
        }
        if e.target == OBJECT_INVALID {
            e.target = object;
        }
        let kind = e.kind;
        let ran = self.handle_event(object, e, name);
        let mut heard = Ok(());
        // The listeners, as `events::tell_listeners` walks them: the list read again at each pass and the object's LISTENER
        // gate asked before each one, an area or the module told through its own script with no gate and no target.
        let mut next = 0;
        while let Some(listener) = crate::scripting::events::next_listener(self.world, object, kind, &mut next) {
            let mut e = EventData::new(crate::scripting::events::LISTENER);
            e.creator = object;
            heard = heard.and(match self.world.get(listener).map(|o| o.kind) {
                Some(ObjectType::Area | ObjectType::Module) => {
                    let name = self.world.get(listener).map(|o| o.script.clone()).unwrap_or_default();
                    self.handle_event(listener, e, &name)
                }
                _ => {
                    let name = crate::scripting::events::event_script(self.world, self.data, listener, e.kind, None);
                    self.deliver(listener, e, &name)
                }
            });
        }
        ran.and(heard)
    }

    /// The event HandleEvent (0x006586D0) and HandleEvent_String (0x006588E0) hand to OBJECT_SELF
    /// at once, by its kind: an area's goes to 0x0067BFB0 and the module's to 0x005FE840, which set
    /// the current event, run the script (`CVirtualMachine::RunScript` 0x00A31E70, its result not
    /// read) and free the event, with no gate, no target set and no listeners; any other object's
    /// to 0x006985F0 (`deliver`). Nothing for an object not there, and nothing for one with no slot 0x18 that is
    /// neither an area nor the module: the party (which GetGameObjectById does not answer), a world map and a pin
    /// have the event freed and no script run (HANDLEEVENT's `JNZ 0x0065888d` at 0x00658855, HandleEvent_String's
    /// at 0x00658A1A).
    pub(crate) fn hand_on(&mut self, object: u32, e: EventData, name: &str) -> Result<(), String> {
        match self.world.get(object).map(|o| o.kind) {
            None => Ok(()),
            Some(ObjectType::Area | ObjectType::Module) => self.handle_event(object, e, name),
            Some(kind) if !kind.has_script_state() => Ok(()),
            Some(_) => self.deliver(object, e, name),
        }
    }

    pub(crate) fn event_value(&mut self, event: EventData) -> Value {
        let id = self.world.keep(EngineData::Event(event));
        Value::Engine(Engine { kind: EVENT, id })
    }

    /// The event a handle on the stack stands for; an empty one for the null handle. That is the
    /// event `RSADD` makes (type 0, no creator or target), which the null handle stands for here.
    /// The exe also has a null event, an array's element past its end, which most event functions
    /// do not test for and fault on, and a few answer apart (SetEventType pushes it back null,
    /// GetEventInteger answers -1: DAOLib dev/script_commands/events.md); here it is the empty
    /// event, as safe.
    pub(crate) fn pop_event(&mut self, m: &mut Machine) -> Result<EventData, String> {
        Ok(self.pop_event_or_null(m)?.unwrap_or_else(|| EventData::new(0)))
    }

    /// As [`Self::pop_event`], with `None` for the null event, the handle that stands for nothing (the exe's null pointer).
    pub(crate) fn pop_event_or_null(&mut self, m: &mut Machine) -> Result<Option<EventData>, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: EVENT, id }) => Ok(match self.world.engine(id) {
                Some(EngineData::Event(e)) => Some(e.clone()),
                _ => None,
            }),
            v => Err(format!("an event wanted, {v:?} found")),
        }
    }

    /// From 0 to 1 (`RandomFloat`, its own stream: random.rs).
    pub(crate) fn random_unit(&mut self) -> f32 {
        self.world.random.unit()
    }

    /// `Random`'s next number below `below`, from the world's generator: kept on the
    /// world, not on the functions, so each script run goes on from where the last left it.
    pub(crate) fn random(&mut self, below: i32) -> i32 {
        self.world.random_below(below)
    }
}

fn arity(command: u16) -> Option<u8> {
    Some(match command {
        PRINT_INTEGER | PRINT_STRING => 2, // PrintInteger, PrintString (the value, bPrepend)
        PRINT_FLOAT => 4,                  // PrintFloat (fFloat, nWidth, nDecimals, bPrepend)
        PRINT_TO_LOG => 1,                 // PrintToLog
        PRINT_OBJECT | PRINT_VECTOR => 2,  // PrintObject, PrintVector (the value, bPrepend)
        PRINT_TO_LOG_AND_FLUSH => 1,       // PrintToLogAndFlush
        PROBE => 2,                        // Probe (sOutput, fValue)
        DEPRECATED_EXECUTE_SCRIPT => 2,    // Deprecated_ExecuteScript (rScript, oTarget)
        RANDOM => 1,                       // Random
        48..=STRING_TO_INT => 1,           // IntToFloat, FloatToInt, IntToString, StringToInt
        FLOAT_TO_STRING => 3,              // FloatToString (fFloat, nWidth, nDecimals)
        GET_LOCAL_INT | GET_LOCAL_FLOAT | GET_LOCAL_STRING | GET_LOCAL_OBJECT => 2, // GetLocalInt, GetLocalFloat, GetLocalString, GetLocalObject
        SET_LOCAL_INT | SET_LOCAL_FLOAT | SET_LOCAL_STRING | SET_LOCAL_OBJECT => 3, // SetLocalInt, SetLocalFloat, SetLocalString, SetLocalObject
        PRINT_TO_LOG_WINDOW => 2,                                                   // PrintToLogWindow
        GET_STRING_LENGTH => 1,                                                     // GetStringLength
        GET_OBJECT_ACTIVE => 1,                                                     // GetObjectActive
        206..=GET_TAG => 1,                  // IsObjectValid, GetObjectType, GetResRef, GetTag
        GET_OBJECT_BY_TAG => 2,              // GetObjectByTag
        GET_LOCAL_EVENT => 2,                // GetLocalEvent
        SET_LOCAL_EVENT => 3,                // SetLocalEvent
        SIGNAL_EVENT => 3,                   // SignalEvent (oObject, evEvent, bProcessImmediate)
        EVENT_COMMAND | IS_EVENT_VALID => 1, // Event, IsEventValid
        GET_CURRENT_EVENT => 0,              // GetCurrentEvent
        GET_EVENT_CREATOR | GET_EVENT_TYPE | GET_EVENT_TARGET => 1, // GetEventCreator, GetEventType, GetEventTarget
        SET_EVENT_CREATOR | SET_EVENT_TYPE => 2, // SetEventCreator, SetEventType
        GET_EVENT_INTEGER | GET_EVENT_FLOAT | GET_EVENT_OBJECT | GET_EVENT_STRING => 2, // GetEventInteger, Float, Object, String
        SET_EVENT_INTEGER | SET_EVENT_FLOAT | SET_EVENT_OBJECT | SET_EVENT_STRING => 3, // SetEventInteger, Float, Object, String
        HANDLE_EVENT => 2, // HandleEvent (evEvent, rScriptName)
        DELAY_EVENT => 4,  // DelayEvent (fSeconds, oObject, evEvent, scriptname)
        GET_AREA => 1,     // GetArea
        GET_MODULE => 0,   // GetModule
        _ => return None,
    })
}

/// The id an event's object list is grown with: `CDataArrays::SetObject` (0x00A5B950) grows the `vector<unsigned int>` by
/// `resize(index + 1)` (0x0063D330, called at 0x00A5B9CF), which value-initialises the new slots to 0, not OBJECT_INVALID.
pub const EVENT_OBJECT_FILL: u32 = 0;

/// AddCommand's behaviour when the call carries none: the handler's local starts at -1 (0x0066E165 path).
const BEHAVIOUR_UNSET: i32 = -1;

/// A script named as the scripts name one (HandleEvent's resource, SetEventScript's, a plot's
/// script), without its extension: ".ncs", or ".nss", as sp_module_item_acq's
/// RESOURCE_SCRIPT_PRE_ITEM_ACQUIRED (R"preev_item_acquired.nss") names the prelude's handler for
/// the darkspawn blood and the treaties (sf-creatures, #18). Only the commands that cut a name themselves cut it
/// (HandleEvent, SetEventScript): the VM's own loader does not. RunScript 0x00A31E70 hands the name to LoadScript
/// 0x00A2DC10, which formats L"%ls%ls" of the name and ".ncs" and asks `Resources::Find` (0x004D5BA0) for that,
/// stripping nothing, so "x.ncs" is asked as "x.ncs.ncs" and misses (DAOLib dev/FILES.md, "A name asked of
/// `Resources::Find`"; #46, #44).
pub(crate) fn script_stem(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".ncs") || lower.ends_with(".nss") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

/// The arguments a script function takes, by its declaration in script.ldf, from whichever
/// module answers it: None for one not here yet. Checked against script.ldf itself by
/// `crates/data/tests/ldf.rs`.
pub fn arity_of(command: u16) -> Option<u8> {
    arity(command)
        .or_else(|| crate::game::combat::attack::arity(command))
        .or_else(|| crate::game::commands::functions::arity(command))
        .or_else(|| crate::world::game::arity(command))
        .or_else(|| crate::world::creature::arity(command))
        .or_else(|| crate::game::items::functions::arity(command))
        .or_else(|| crate::scripting::strings::arity(command))
        .or_else(|| crate::game::effects::functions::arity(command))
        .or_else(|| crate::gui::functions::arity(command))
        .or_else(|| crate::world::objects::functions::arity(command))
        .or_else(|| crate::game::combat::functions::arity(command))
        .or_else(|| crate::game::party::script_commands::arity(command))
}

/// GetTeam's default object type number, the creature's (0x0066E5D6 keeps 6): floor(log2(mask)) + 1 of OBJECT_TYPE_CREATURE.
const GET_TEAM_DEFAULT_TYPE: i32 = 6;

/// The argument count from which its handler 0x00665B20 pops the script name (`00665bbd CMP argc,5 / JL`, 5).
const PLOT_ACTION_COOLDOWN_SCRIPT_ARGS: u8 = 5;

/// The argument count from which `ScriptCommand::SHOWSTARTMENU` 0x0066A5A0 pops bShowCredits (`0066a5cf CMP argc,0 /
/// 0066a5dc JLE`: more than 0, so 1).
const SHOW_START_MENU_CREDITS_ARGS: u8 = 1;

impl Host for Functions<'_> {
    /// `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60): the command's handler run with the call's argument count
    /// (CALL EDX at 0x0064DD81), its answer the script's. The exe keeps the handlers as a table of pointers (this+0xC);
    /// here the command picks its module's `match` arm. A number whose slot is empty (649, 650, 729) answers -642 before
    /// anything is popped (`JZ` at 0x0064DD76): those arms' `Err`, in gui/functions.rs and combat/functions.rs.
    /// Left: the table's bound (`CMP EDX,0x35F / JGE` at 0x0064DD64, the same -642). No shipped script calls a number
    /// past 862, the last the exe registers (IsPackageLoaded) and past script.ldf's last, which the compiler emits
    /// alone; such a number has no arity here and fails the script unpopped all the same.
    fn call(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        // The commands whose handlers pop their last argument only where the instruction carries it, else take it as the
        // default: GetPartyPlotFlag's nCallScript with more than 3 (0x00660200), SetPartyPlotFlag's with more than 4
        // (0x0065FB90), SetCanLevelUp's unused int with more than 1 (0x00662EA0), the 2DA file name of GetM2DAString
        // (0x00653EF0), GetM2DAResource (0x00654150), GetM2DAFloat (0x006547C0) and GetM2DAInt (0x006544F0) with more than 3
        // (the empty name), of GetM2DARows (0x006549D0) with more than 1, of GetM2DARowIdFromRowIndex (0x006543B0) with
        // more than 2, and SpawnBodyBag's bForce with more than 1
        // (0x0065E3D6), BeginTrainingStep's event argument with more than 2 (0x006637A2) and HighlightGuiElement's with more than 1
        // (0x00663D5E). A shorter call has the default put under its arguments here, so the handlers pop as for a full one.
        let default = match command {
            // GETPARTYPLOTFLAG 0x00660200: `006602c4 CMP dword ptr [ESP+0x50],0x3 / JLE 0x006602df` skips the pop.
            GET_PARTY_PLOT_FLAG if args <= 3 => Some(Value::Int(0)),
            // SETPARTYPLOTFLAG 0x0065FB90: `0065fc74 CMP dword ptr [ESP+0x54],0x5 / JL 0x0065fc8f`.
            SET_PARTY_PLOT_FLAG if args < 5 => Some(Value::Int(0)),
            // SETCANLEVELUP 0x00662EA0 (registered as 0x2F8: `00679063 PUSH 0x662ea0 / PUSH 0x2f8 / CALL 0x0064dd40`, at
            // 0x00679068): `00662ec5 CMP dword ptr [ESP+0xc],0x2 / JL 0x00662ee0`.
            SET_CAN_LEVEL_UP if args < 2 => Some(Value::Int(0)),
            // PLAYSOUNDSET 0x006624C0 (registered as COMMAND_PLAYSOUNDSET 479: `00677be2 PUSH 0x6624c0 / PUSH 0x1df`
            // in InitializeCommands 0x00675210): the probability float is popped for more than 2 arguments
            // alone, else it stays 0.0 (`00662557 CMP dword ptr [ESP+0x4C],0x2 / JLE`).
            PLAY_SOUND_SET if args <= 2 => Some(Value::Float(0.0)),
            // EFFECTAREAOFEFFECT 0x00662610 (COMMAND_EFFECTAREAOFEFFECT 634: `00678c75 PUSH 0x662610 / PUSH 0x27a`): the
            // visual effect int is popped for more than 2 arguments alone (`006626cc CMP argc,2 / JLE`), else 0.
            EFFECT_AREA_OF_EFFECT if args <= 2 => Some(Value::Int(0)),
            // SETDEATHHINT 0x00660DC0 (COMMAND_SETDEATHHINT 321: `00676ff5 PUSH 0x660dc0 / PUSH 0x141`): the 2DA reference
            // is popped for 2 or more arguments alone (`00660e25`), else it stays 205 (0xCD).
            SET_DEATH_HINT if args < 2 => Some(Value::Int(205)),
            // SETLOADHINT 0x00660EE0 (COMMAND_SETLOADHINT 322): the 2DA reference is popped for 2 or more arguments alone
            // (`CMP argc,2 / JL` at 0x00660F38), else it stays 206 (0xCE, set at 0x00660F3D).
            SET_LOAD_HINT if args < 2 => Some(Value::Int(206)),
            // GetM2DAString 9, GetM2DAResource 13, GetM2DAFloat 138, GetM2DAInt 667: `CMP argc,3 / JLE` skips the file's pop.
            GET_M2DA_STRING | GET_M2DA_RESOURCE | GET_M2DA_FLOAT | GET_M2DA_INT if args <= 3 => {
                Some(Value::String(Arc::from("")))
            }
            // RemoveItemsByTag 0x006660C0: the count is popped for 3 or more arguments alone, else it stays -1, all
            // (`CMP argc,3 / JL` at 0x00666161 skips the StackPopInteger).
            REMOVE_ITEMS_BY_TAG if args < 3 => Some(Value::Int(-1)),
            // REMOVEITEMFROMINVENTORY 0x0066C400 (RemoveItem): the count is popped for 2 or more arguments alone, else it stays
            // -1, the whole item (`CMP argc,2 / JL` at 0x0066C45D, the -1 set at 0x0066C455).
            REMOVE_ITEM if args < 2 => Some(Value::Int(-1)),
            // GetM2DARows 11: the string is popped only for more than 1 argument (0x00654A46).
            GET_M2DA_ROWS if args < 2 => Some(Value::String(Arc::from(""))),
            // GETM2DAROWIDFROMROWINDEX 0x006543B0: the file name is popped for more than 2 arguments alone (`0065441f CMP
            // argc,0x2 / JLE`), else it stays the empty name (constructed at 0x0065441A).
            GET_M2DA_ROW_ID_FROM_ROW_INDEX if args <= 2 => Some(Value::String(Arc::from(""))),
            // ApplyEffectOnObject (handler 0x0065CA20): `5 < argc` before the ability's pop (0x0065CAB5);
            // a call with fewer leaves the ability 0. (The creator is popped for every call.)
            ENGINE_APPLY_EFFECT_ON_OBJECT if args < 6 => Some(Value::Int(0)),
            // SetAbilityResult (handler 0x0065E050): the projectile target is popped only for more than
            // 2 arguments (`CMP [EBP+0xc],2` at 0x0065E09D, `JLE` at 0x0065E0A9); a call with fewer leaves it 0 (0x0065E0A1).
            SET_ABILITY_RESULT if args <= 2 => Some(Value::Int(0)),
            // SpawnBodyBag 672: bForce is popped only for more than 1 argument (0x0065E3D6).
            SPAWN_BODY_BAG if args < 2 => Some(Value::Int(0)),
            // BeginTrainingStep (0x00663760): the event argument is popped only for more than 2 arguments, else it is 0
            // (`006637a2 JLE 0x006637b7` after `CMP argc,2` at 0x00663796, the local zeroed at 0x0066379b).
            BEGIN_TRAINING_STEP if args <= 2 => Some(Value::Int(0)),
            // HighlightGuiElement (0x00663D30): the argument is popped only for more than 1 argument, else it is 0
            // (`00663d5e JLE 0x00663d73` after `CMP argc,1` at 0x00663d52, the local zeroed at 0x00663d57).
            HIGHLIGHT_GUI_ELEMENT if args <= 1 => Some(Value::Int(0)),
            // GETITEMINEQUIPSLOT 0x00669C70: the set is popped for 3 or more arguments alone (`0x00669CB2 CMP argc,0x3`, `0x00669CBB JL`), else -1.
            GET_ITEM_IN_EQUIP_SLOT if args < 3 => Some(Value::Int(-1)),
            // CHARGEN_CLEARABILITYLIST 0x0066A0D0: the kind is popped for more than 1 argument alone (`CMP argc,1 / JLE`
            // at 0x0066A106), else 0.
            CHAR_GEN_CLEAR_ABILITY_LIST if args <= 1 => Some(Value::Int(0)),
            // SETCOOLDOWN 0x0066A150 (COMMAND_SETCOOLDOWN 194): the tag is popped for 4 or more arguments alone, else it is
            // the empty string (`CMP argc,4 / JL` at 0x0066A1E6).
            SET_COOLDOWN if args < 4 => Some(Value::String(Arc::from(""))),
            // SETQUICKSLOT 0x0066B690 (COMMAND_SETQUICKSLOT 748): the item's tag is popped for more than 3 arguments alone,
            // else it stays the empty string (`CMP argc,3 / JLE` at 0x0066B72A).
            SET_QUICKSLOT if args <= 3 => Some(Value::String(Arc::from(""))),
            // GETREMAININGCOOLDOWN 0x0066A280 (COMMAND_GETREMAININGCOOLDOWN 195): the tag for 3 or more arguments alone
            // (`CMP argc,3 / JL` at 0x0066A2FC).
            GET_REMAINING_COOLDOWN if args < 3 => Some(Value::String(Arc::from(""))),
            // SETWORLDMAPLOCATIONSTATUS 0x0066DC90 (COMMAND_SETWORLDMAPLOCATIONSTATUS 753): the suppress-flash flag for more
            // than 2 arguments alone, else FALSE (`CMP argc,2 / JLE` at 0x0066DCD2).
            SET_WORLD_MAP_LOCATION_STATUS if args <= 2 => Some(Value::Int(0)),
            // ADDCOMMAND 0x0066E0E0 (COMMAND_ADDCOMMAND 533): the behaviour for more than 4 arguments alone, else -1
            // (`0066e165 CMP argc,4 / JLE`).
            ADD_COMMAND if args <= 4 => Some(Value::Int(BEHAVIOUR_UNSET)),
            // GetTeam 808 (0x0066E570): the type is popped for more than 1 argument alone (`0066E5D6 CMP argc,1 / JLE`), else it
            // stays 6, the creature's number, OBJECT_TYPE_CREATURE (32) as a script's mask.
            GET_TEAM if args <= 1 => Some(Value::Int(1 << (GET_TEAM_DEFAULT_TYPE - 1))),
            // GetCreaturesInMeleeRing 205 (0x006712F0): the ring is popped for more than 4 arguments alone (`0x006713A1`), else 0.
            GET_CREATURES_IN_MELEE_RING if args <= 4 => Some(Value::Int(0)),
            // GetItemsInInventory 180 (0x00672410): bIgnorePlotItems is popped for more than 4 arguments alone (`006724F7`), else 0.
            GET_ITEMS_IN_INVENTORY if args <= 4 => Some(Value::Int(0)),
            // GetObjectsInArea 707 (0x00672CC0, command 0x2C3): the tag is popped for more than 1 argument alone (`00672D3A`), else empty.
            GET_OBJECTS_IN_AREA if args <= 1 => Some(Value::String(Arc::from(""))),
            // SetPlotActionCooldown 861 (0x00665B20): the script name is popped for more than 4 arguments alone
            // (`CMP argc,5 / JL` at 0x00665BBD), else it stays empty.
            SET_PLOT_ACTION_COOLDOWN if args < PLOT_ACTION_COOLDOWN_SCRIPT_ARGS => Some(Value::String(Arc::from(""))),
            // SHOWSTARTMENU 0x0066A5A0: bShowCredits is popped for 1 or more arguments alone (`CMP argc,0 / JLE` at
            // 0x0066A5DC), else it stays 0 (0x0066A5D4).
            SHOW_START_MENU if args < SHOW_START_MENU_CREDITS_ARGS => Some(Value::Int(0)),
            // WorldMapStartTravelling 696 (`ScriptCommand::WORLDMAPSTARTTRAVELLING` 0x00665060): the source pin is popped for
            // more than 2 arguments alone (`006650ff CMP argc,2 / JLE`), else it stays -1 (set at 0x00665104), no pin.
            WORLD_MAP_START_TRAVELLING if args <= 2 => Some(Value::Object(OBJECT_INVALID)),
            // DisplayFloatyMessage 744 (`ScriptCommand::DISPLAYFLOATYMESSAGE` 0x00662180): the duration is popped for more
            // than 4 arguments alone (`00662258 CMP argc,4 / JLE`), else it stays 0.0 (`FLDZ` 0x006621C0, stored at 0x006621C8).
            DISPLAY_FLOATY_MESSAGE if args <= 4 => Some(Value::Float(0.0)),
            // ADJUSTFOLLOWERAPPROVAL 0x006610D0 (COMMAND_ADJUSTFOLLOWERAPPROVAL 324): bNotify is popped for more than 2
            // arguments alone (`0066110d CMP argc,2 / JLE`), else it stays 0 (set at 0x006610DD).
            ADJUST_FOLLOWER_APPROVAL if args <= 2 => Some(Value::Int(0)),
            // SETFACINGOBJECT 0x00655790 (command 24): bInvert is popped for more than 2 arguments alone (`006557de CMP
            // argc,2 / JLE`), else it stays 1, toward the target (set at 0x006557E2).
            SET_FACING_OBJECT if args <= 2 => Some(Value::Int(1)),
            // SHOWAREAUNLOCKEDNOTIFICATION 0x00663BD0 (command 723): the image is popped for more than 1 argument alone
            // (`00663c55 CMP argc,1 / JLE 0x00663c70`), else it stays the empty string (constructed at 0x00663C12).
            SHOW_AREA_UNLOCKED_NOTIFICATION if args <= 1 => Some(Value::String(Arc::from(""))),
            // SIGNALEVENT 0x00657E40 (command 105): bProcessImmediate is popped for more than 2 arguments alone (`00657e84
            // CMP argc,2 / JLE 0x00657e9f`), else it stays 0, queued (zeroed at 0x00657E51).
            SIGNAL_EVENT if args <= 2 => Some(Value::Int(0)),
            // DELAYEVENT 0x00657F30 (command 128): the script name is popped for 4 or more arguments alone (`00657faa CMP
            // argc,4 / JL 0x00657fe8`), else it stays the empty string (constructed at 0x00657FA5): none given.
            DELAY_EVENT if args < 4 => Some(Value::String(Arc::from(""))),
            _ => None,
        };
        let args = if let Some(default) = default {
            let given: Vec<Value> = (0..args).map(|_| m.pop()).collect::<Result<_, _>>()?;
            m.push(default);
            for v in given.into_iter().rev() {
                m.push(v);
            }
            args + 1
        } else {
            args
        };
        // COMMAND_ISPACKAGELOADED, registered by the exe but not in script.ldf: pops the package's name and pushes
        // whether it is loaded (0x006657B0 → 0x005FBC10 on the ModuleResourceManager, `[app+0xC0]`; DAOLib
        // dev/script_commands/item_prop.md): whether the name, in any ASCII case, is in the RUNNING CAMPAIGN's .cif
        // CampaignCIFPackagesList (+0x84, filled by LoadModuleResources 0x005FCE80 at 0x005FD8E1; core's
        // Campaign::packages), NOT from the add-ins (GetPRCEnabled 828 is the add-in test). Single Player lists none,
        // so it answers 0 there.
        // The handler pops the one string whatever the call's count (StackPopString at 0x006657F9; no argc is read).
        if command == IS_PACKAGE_LOADED {
            let name = m.pop_string()?;
            m.push(Value::Int(self.world.is_package_loaded(&name).into()));
            return Ok(());
        }
        // COMMAND_REQUESTTARGET (`ScriptCommand::REQUESTTARGET` 0x00664840; its only caller is vgk400ar_siege_ext_a, twice): pops an int
        // (the target-type mask), two floats (the first the aim's radius; the second unused by `BeginScriptTargeting`), an int
        // (the event number), an object (the event's recipient) and, with more than four arguments, a string. In the explore
        // (0) or combat (1) mode alone (0x00664933; not the conversation mode) it begins the script aim
        // (`GameModeExplore::BeginScriptTargeting` 0x0070BB70) with OBJECT_SELF as the caller; the host begins it from the
        // request. The command pushes nothing.
        if command == REQUEST_TARGET {
            let target_type = m.pop_int()?;
            let radius = m.pop_float()?;
            let _unused = m.pop_float()?;
            let event = m.pop_int()?;
            let receiver = m.pop_object()?;
            let text = if args > 4 {
                m.pop_string()?.to_string()
            } else {
                String::new()
            };
            let caller = m.caller;
            self.world
                .interface
                .request_target(caller, target_type, radius, event, receiver, text);
            return Ok(());
        }
        // PrintToLogWindow (handler 0x0064E370): pops the text (0x0064E3BA), and the prefix only with a second argument; it shows
        // nothing (the log line here is Paragon's trace). A failed pop is the script's -639.
        // `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230) is the same body on the client's machine: the text popped
        // (0x006D4280), the prefix with 2 arguments or more (`CMP nArgs,2 / JL`, 0x006D4292-0x006D42A2; the pop at
        // 0x006D42AF), a failed pop -639 (0x006D42DC), else 0 (0x006D434C).
        // Left of it: the `GUI::PrintToLogWindowMessage` (text, prefix, true; 0x006D42F3) it sends to the GUI system
        // (0x006D430E). No handler is filed for that class (its class info 0x00BF6EB0 is named by its own GetType and
        // InitType alone), and the one for its parent `GUIMessage` is `GameModeController`'s (0x006405D0), not the
        // receiver's; the GUI system's catch-all for `Message` (0x00523920, filed by 0x00523CF0) passes it to its
        // `ScaleformManager` (+0x120, set at 0x00523E3B), whose handlers are the movie and cursor messages' alone: the
        // lookup (`MessageRegistry::Find` 0x004D82A0) finds none there. Nothing is drawn or stored.
        // Left too: its slot in the client's own table, 41 (0x006DB633, `CClientVirtualMachineCommands::InitializeCommands`
        // 0x006DB420). Paragon runs every script on the one machine, by script.ldf's numbers, where this is 82.
        if command == PRINT_TO_LOG_WINDOW {
            let s = m.pop_string()?; // 0x0064E3BA
            // 0x0064E370: `CMP argcount,2 / JL` at 0x0064E3D6 skips the second StackPopString (0x0064E3E3).
            if args >= 2 {
                m.pop_string()?;
            }
            self.log.push(s.to_string());
            return Ok(());
        }
        // SendGameEventRunDatabase (handler 0x0064E4E0): pops, each with its type checked (a failed pop is -639), an int, two
        // objects, two ints and two strings, and a third string only with 8 arguments or more; else the exe fills a default
        // string. It sends nothing, the game's telemetry.
        if command == SEND_GAME_EVENT_RUN_DATABASE {
            m.pop_int()?; // 0x0064E5BC
            m.pop_object()?; // 0x0064E5D4
            m.pop_object()?; // 0x0064E5EC
            m.pop_int()?; // 0x0064E600
            m.pop_int()?; // 0x0064E614
            m.pop_string()?; // 0x0064E628
            m.pop_string()?; // 0x0064E63C
            // 0x0064E4E0: `CMP argcount,8 / JL` at 0x0064E64D skips the eighth pop (0x0064E65E); a failed pop leaves by the error exit at 0x0064E6E9 (the pop's `?` here).
            if args >= 8 {
                m.pop_string()?;
            }
            return Ok(());
        }
        let wanted = arity_of(command).ok_or_else(|| format!("script function {command} is not here yet"))?;
        // More than script.ldf declares only where the exe's handler pops more by the call's count (the
        // shipped scripts were compiled with such parameters: CommandFly's second int, 82 calls).
        if !(wanted..=wanted + crate::game::commands::functions::undeclared_arguments(command)).contains(&args) {
            return Err(format!(
                "script function {command} takes {wanted} arguments, given {args}"
            ));
        }
        if crate::game::combat::attack::arity(command).is_some() {
            return self.attack_function(m, command);
        }
        if crate::game::commands::functions::arity(command).is_some() {
            return self.command_function(m, command, args);
        }
        if crate::world::game::arity(command).is_some() {
            return self.game_function(m, command);
        }
        if crate::world::creature::arity(command).is_some() {
            return self.creature_function(m, command);
        }
        if crate::game::items::functions::arity(command).is_some() {
            return self.item_function(m, command);
        }
        if crate::scripting::strings::arity(command).is_some() {
            return self.string_function(m, command);
        }
        if crate::game::effects::functions::arity(command).is_some() {
            return self.effect_function(m, command);
        }
        if crate::gui::functions::arity(command).is_some() {
            return self.interface_function(m, command);
        }
        if crate::world::objects::functions::arity(command).is_some() {
            return self.object_function(m, command);
        }
        if crate::game::combat::functions::arity(command).is_some() {
            return self.combat_function(m, command);
        }
        if crate::game::party::script_commands::arity(command).is_some() {
            return self.party_function(m, command);
        }
        match command {
            // PrintInteger 0x0064DF50: pops the value, then bPrepend; the exe writes nothing (the log line here is Paragon's trace).
            PRINT_INTEGER => {
                let n = m.pop_int()?;
                m.pop_int()?;
                self.log.push(n.to_string());
            }
            // PrintFloat 0x0064DFA0: four pops, the float never written by the exe (the log line here is Paragon's trace).
            PRINT_FLOAT => {
                let f = m.pop_float()?;
                let width = m.pop_int()?;
                let decimals = m.pop_int()?;
                m.pop_int()?;
                self.log.push(float_to_string(f, width, decimals));
            }
            // PrintString 0x0064E0F0: two pops, nothing written by the exe (the log line here is Paragon's trace).
            PRINT_STRING => {
                let s = m.pop_string()?;
                m.pop_int()?;
                self.log.push(s.to_string());
            }
            // `ScriptCommand::PRINTTOLOG` 0x00668820: the string peeked (`StackPeekString` 0x00A2D1E0, called at 0x0066882E; a
            // cell that is no string fails the command, -639 at 0x00668837, the stack untouched, as `pop_string`'s `Err`
            // leaves it), written on the Script channel ([`SCRIPT_LOG_CHANNEL`], `PUSH 0x14` at 0x00668869; `ECLog::LogNoFlush`
            // at 0x0066887B), then its cell popped (`StackPopCells(1)` at 0x0066888B). The line is Paragon's trace's own form,
            // as LogTrace's: the exe's file line (format 0x00B03AB0, source 0x00B082F8 and line 0x1025) is `ECLog`'s to shape.
            PRINT_TO_LOG => {
                let s = m.pop_string()?;
                self.log
                    .push(format!("[{}] {s}", crate::world::game::SCRIPT_LOG_CHANNEL));
            }
            // PrintToLogAndFlush 0x0064E250 (pops, writes nothing; the log line here is Paragon's trace).
            PRINT_TO_LOG_AND_FLUSH => {
                let s = m.pop_string()?;
                self.log.push(s.to_string());
            }
            // PrintObject 0x0064E1A0: pops the object and bPrepend, never looks it up.
            PRINT_OBJECT => {
                // The object's id, as ObjectToString writes it.
                let o = m.pop_object()?;
                m.pop_int()?;
                self.log.push(format!("{o:x}"));
            }
            // PrintVector 0x0064E1F0: pops the vector and bPrepend, nothing else.
            PRINT_VECTOR => {
                // As VectorToString writes it.
                let v = m.pop_vector()?;
                m.pop_int()?;
                self.log.push(format!("{:.3} {:.3} {:.3}", v.x, v.y, v.z));
            }
            // Probe 0x0064E8B0: pops the string, then the float (0x0064E8F0), and uses neither: no log line, no state.
            PROBE => {
                m.pop_string()?;
                m.pop_float()?;
            }
            DEPRECATED_EXECUTE_SCRIPT => {
                // Deprecated_ExecuteScript (0x00653DE0, DAOLib dev/script_commands/actionsys.md):
                // the script run at once, nested, with no event, the caller going on when it ends.
                // Its OBJECT_SELF is the target where that is an object; for one that is not, the
                // script still runs, OBJECT_SELF invalid (script.ldf's "will fail" is not so). An
                // empty name, or a script that does not load, runs nothing (RunScript returns at
                // once; the handler drops its EAX, going straight on to the strings' destructors at
                // 0x00653EAD). The name goes to RunScript (0x00A31E70) as popped,
                // nothing cut: its loader (0x00A2DC10) appends ".ncs" to it, so "x.ncs" misses.
                let name = m.pop_string()?;
                let target = m.pop_object()?;
                if name.is_empty() {
                    return Ok(());
                }
                let target = if self.world.get(target).is_some() {
                    target
                } else {
                    OBJECT_INVALID
                };
                let scripts = self
                    .scripts
                    .as_deref_mut()
                    .ok_or("Deprecated_ExecuteScript with no scripts to run")?;
                let Some(script) = scripts.load(&name) else {
                    return Ok(());
                };
                let mut inner = Functions {
                    world: &mut *self.world,
                    log: Vec::new(),
                    event: None,
                    scripts: Some(scripts),
                    data: self.data,
                };
                let mut machine = Machine::default();
                machine.caller = target;
                let result = machine.run(&script, &mut inner);
                self.log.append(&mut inner.log);
                // EXECUTESCRIPT drops RunScript's answer (the CALL at 0x00653EA8, EAX unread before `XOR EAX,EAX` at
                // 0x00653ECC): a script that aborts ends alone, and the caller goes on. Its error is logged, as an
                // event script's is (`run_event_script`).
                if let Err(e) = result {
                    self.log.push(format!("Deprecated_ExecuteScript {name}: {e}"));
                }
            }
            // Random 0x0064EAB0 (random.rs: n = 0 answers 0 with no draw, else the next word modulo n).
            RANDOM => {
                let below = m.pop_int()?;
                let n = self.random(below);
                m.push(Value::Int(n));
            }
            // IntToFloat 0x0064F3A0, FloatToInt 0x0064F3F0 (truncates; NaN and out of range give i32::MIN, the x87's
            // integer indefinite, where Rust would saturate), IntToString 0x0064F440, StringToInt 0x0064F510,
            // FloatToString 0x00669100 (the width is the whole field's, padded with spaces).
            INT_TO_FLOAT => {
                let i = m.pop_int()?;
                m.push(Value::Float(i as f32));
            }
            FLOAT_TO_INT => {
                let f = m.pop_float()?;
                m.push(Value::Int(if f.is_nan() || f.abs() >= 2_147_483_648.0 {
                    i32::MIN
                } else {
                    f as i32
                }));
            }
            INT_TO_STRING => {
                let i = m.pop_int()?;
                m.push(text(i.to_string()));
            }
            STRING_TO_INT => {
                let s = m.pop_string()?;
                m.push(Value::Int(leading_int(&s)));
            }
            FLOAT_TO_STRING => {
                let f = m.pop_float()?;
                let width = m.pop_int()?;
                let decimals = m.pop_int()?;
                m.push(text(float_to_string(f, width, decimals))); // 0x00669100
            }
            // GetLocalInt 0x00655FA0, GetLocalFloat 0x00656290, GetLocalString 0x00656590, GetLocalObject 0x006568D0: handler (DAOLib dev/script_commands)
            GET_LOCAL_INT | GET_LOCAL_FLOAT | GET_LOCAL_STRING | GET_LOCAL_OBJECT => {
                // ForScript_GetLocalInt (0x00702E90), Float (0x00702EC0), String (0x00702EF0), Object (0x00702FB0): the
                // type's own table, so one name can be an int and a float apart; the type's default on a miss, a
                // destroyed object's stored id returned as it is.
                let object = m.pop_object()?;
                let name = m.pop_string()?;
                // The table (GETLOCALINT 0x00655FA0, the other three alike): an area's (type byte 4, slot 8's +0x260,
                // 0x00656056), the module's (3, slot 0x1C's +0x394, 0x0065606B), else slot 0x18's +0x2E0, which the party,
                // a world map and a pin do not answer (0x00656085): no table, the type's default whatever was stored.
                let locals = self
                    .world
                    .get(object)
                    .filter(|o| o.kind.has_script_state())
                    .map(|o| &o.locals);
                m.push(match command {
                    GET_LOCAL_INT => Value::Int(locals.and_then(|l| l.ints.get(&*name)).copied().unwrap_or(0)),
                    GET_LOCAL_FLOAT => Value::Float(locals.and_then(|l| l.floats.get(&*name)).copied().unwrap_or(0.0)),
                    GET_LOCAL_STRING => text(locals.and_then(|l| l.strings.get(&*name)).cloned().unwrap_or_default()),
                    _ => Value::Object(
                        locals
                            .and_then(|l| l.objects.get(&*name))
                            .copied()
                            .unwrap_or(OBJECT_INVALID),
                    ),
                });
            }
            // SetLocalInt 0x00656120, SetLocalFloat 0x00656420, SetLocalString 0x00656750, SetLocalObject 0x00656A50: handler (DAOLib dev/script_commands)
            SET_LOCAL_INT | SET_LOCAL_FLOAT | SET_LOCAL_STRING | SET_LOCAL_OBJECT => {
                // ForScript_SetLocalInt (0x00703DB0), Float (0x00703DF0), String (0x00703E30), Object (0x00703E70): the
                // handler asks for no creation (`create` 0), so a name the object's template did not declare under this
                // type, which makes FindOrCreateVariable answer null (the `JZ` at 0x00703E03 then writes nothing), is left alone (DAOLib dev/script_commands/vars.md). That holds where the host says its objects'
                // locals are declared first (`Data::locals_declared_first`); until then a set makes the name.
                let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
                let object = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                // The value's typed pop comes before the object is looked up (SETLOCALINT 0x00656120: StackPopInteger at
                // 0x006561C5, GetGameObjectById at 0x006561D9; the other three alike): a value of the wrong type fails
                // the script whatever the object.
                let value = match (command, m.pop()?) {
                    (SET_LOCAL_INT, v @ Value::Int(_))
                    | (SET_LOCAL_FLOAT, v @ Value::Float(_))
                    | (SET_LOCAL_STRING, v @ Value::String(_))
                    | (SET_LOCAL_OBJECT, v @ Value::Object(_)) => v,
                    (_, v) => return Err(format!("SetLocal ({command}) given {v:?}")),
                };
                // The table as the getters find it (0x006561E7-0x0065621F): an area's, the module's, else slot 0x18's,
                // which the party, a world map and a pin do not answer (`JZ` at 0x00656214): nothing is written.
                if let Some(o) = self.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
                    let l = &mut o.locals;
                    // The setters' flag argument is 1 (0x0065685C): the variable's changed byte is set, which every
                    // write through `Vars` does.
                    match value {
                        Value::Int(v) => store(&mut l.ints, name, v, declared_first),
                        Value::Float(v) => store(&mut l.floats, name, v, declared_first),
                        Value::String(v) => store(&mut l.strings, name, v.to_string(), declared_first),
                        Value::Object(v) => store(&mut l.objects, name, v, declared_first),
                        _ => unreachable!("matched above"),
                    }
                }
            }
            GET_STRING_LENGTH => {
                let s = m.pop_string()?;
                m.push(Value::Int(s.encode_utf16().count() as i32)); // in UTF-16 units (0x00657CC0)
            }
            GET_OBJECT_ACTIVE => {
                let object = m.pop_object()?;
                m.push(Value::Int(self.world.get(object).is_some_and(|o| o.is_active()).into()));
            }
            IS_OBJECT_VALID => {
                // IsObjectValid (0x006593C0, DAOLib dev/script_commands/objects.md): any object
                // there, an area and the module too, but not the party, which the exe's object
                // array does not answer as one. An object whose destroy is pending stays valid
                // until the destroy event comes.
                let object = m.pop_object()?;
                let valid = self.world.get(object).is_some_and(|o| o.kind != ObjectType::Party);
                m.push(Value::Int(valid.into()));
            }
            // GetObjectType 0x00659470: handler (DAOLib dev/script_commands)
            GET_OBJECT_TYPE => {
                let object = m.pop_object()?;
                // The party is not answered by the object array's lookup (0x00659470, as IsObjectValid): type 0 (the null answer's branch, 0x006594A9).
                let kind = self.world.get(object).filter(|o| o.kind != ObjectType::Party);
                m.push(Value::Int(kind.map_or(0, |o| o.kind.bit())));
            }
            // GetTag 0x006596A0: handler (DAOLib dev/script_commands)
            GET_RES_REF | GET_TAG => {
                let object = m.pop_object()?;
                let o = self.world.get(object);
                m.push(text(
                    o.map(|o| {
                        if command == GET_RES_REF && !o.kind.has_script_state() {
                            // GetResRef (0x006594E0): an object with no slot 0x18 (`JZ` at 0x0065958A) has its resref read by
                            // its type byte alone, an area's (4, slot 8's ResRef at +0x80) or the module's (3, slot 0x1C's); the
                            // party, a world map and a pin are none of these: the empty resref (`JNZ 0x00659641` at 0x006595EA).
                            String::new()
                        } else if command == GET_RES_REF {
                            // GetResRef (0x006594E0): the wide string at +0x1CC, the resref the creature was loaded from
                            // (CCCreature::LoadTemplate 0x006A27B0: ResRef::ToCString). A pooled creature was made by
                            // CreatePoolCreatures from the pool's resource as given, extension and all.
                            o.creature
                                .pool
                                .as_ref()
                                .map_or_else(|| o.resref.clone(), |p| p.name.clone())
                        } else if matches!(o.kind, ObjectType::Party | ObjectType::Map) {
                            // GetTag (0x006596A0): an object with no slot 0x18 (0x00659730) has its tag read by its type
                            // byte alone, an area's (4, +0x180), the module's (3, +0x24C) or a pin's (0x11, +0x130); any other,
                            // the party and a world map, leaves the empty string (`JNZ 0x0065978f` at 0x0065976F).
                            String::new()
                        } else {
                            o.tag.clone()
                        }
                    })
                    .unwrap_or_default(),
                ));
            }
            // GetObjectByTag 0x006597E0: handler (DAOLib dev/script_commands)
            GET_OBJECT_BY_TAG => {
                // GetObjectByTag: the module's tag index (World::by_tag); a negative nNth
                // finds nothing.
                let tag = m.pop_string()?;
                let nth = m.pop_int()?;
                let found = usize::try_from(nth).ok().and_then(|n| self.world.by_tag(&tag, n));
                m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
            }
            GET_AREA => {
                // GetArea (0x00655000, objects.md): the object's area by `GetObjectById`, so an
                // area, the module or the party gives OBJECT_INVALID, not itself or the module; an item's is its own
                // stored dword like any other's (`World::area_of`, `MOV ESI, [EAX+0x254]` at 0x00655048).
                let object = m.pop_object()?;
                m.push(Value::Object(self.world.area_of(object)));
            }
            // GetModule 0x00669850: handler (DAOLib dev/script_commands)
            GET_MODULE => m.push(Value::Object(self.world.module())),
            // GetLocalEvent 0x006571F0: handler (DAOLib dev/script_commands)
            GET_LOCAL_EVENT => {
                // GetLocalEvent: the object popped (0x0065723E), then the name (0x00657269). The table as the other
                // getters find it: an area's (type byte 4, slot 8's +0x260, 0x006572B3), the module's (3, slot 0x1C's
                // +0x394, 0x006572C6), else slot 0x18's +0x2E0, which the party, a world map and a pin do not answer
                // (`JZ` at 0x006572D5). There ForScript_GetLocalEvent (0x007030C0) answers a copy of the stored event,
                // or a new default one (type 0) for a name not stored. With no object, or no table, the pointer stays
                // null (EDI zeroed at 0x0065723C) and StackPushEngineStructure(0, null) (0x0065731D) pushes the null
                // event, which GetEventInteger answers -1 for, not the default one.
                let object = m.pop_object()?;
                let name = m.pop_string()?;
                let Some(locals) = self
                    .world
                    .get(object)
                    .filter(|o| o.kind.has_script_state())
                    .map(|o| &o.locals)
                else {
                    m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
                    return Ok(());
                };
                let e = locals.events.get(&*name).cloned().unwrap_or_else(|| EventData::new(0));
                let v = self.event_value(e);
                m.push(v);
            }
            // SetLocalEvent 0x00657380: handler (DAOLib dev/script_commands)
            SET_LOCAL_EVENT => {
                let object = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let e = self.pop_event(m)?;
                // ForScript_SetLocalEvent (0x00703F80): a declared name only, as the other setters (`create` 0, pushed at
                // 0x006574AD); a copy of the event stored. The table as GetLocalEvent finds it (0x00657446-0x00657489):
                // an area's, the module's, else slot 0x18's, which the party, a world map and a pin do not answer (`JZ`
                // at 0x00657476): nothing is written. The three pops come before the object is looked up (0x0065743B).
                // Left: the null event, which the handler hands ForScript_SetLocalEvent unchecked (0x006574A7) and
                // CScriptEvent_copy (0x0069CB10) reads through, a fault in the exe; here it stores the empty event. And
                // a set over an event already held: CScriptEvent::operator= (0x00702650) copies the popped event's array
                // pointers, not the arrays, and the handler then frees the popped event (0x006574CA), so the exe's
                // stored event is left on freed memory; here the stored event is the value given.
                let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
                if let Some(o) = self.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
                    store(&mut o.locals.events, name, e, declared_first);
                }
            }
            SIGNAL_EVENT => {
                // With bProcessImmediate the engine delivers at once (`AIMaster::DeliverNow` 0x0064AD80, which calls
                // `ProcessEvent` before it returns, 0x0064ADD0): the object's script runs inside the call, before the
                // calling script goes on (`run_event_script`); without, through AddEventDeltaTime(0, 0) (0x00657EDE), which
                // waits for the next drain and while the world is held (`World::queue_delayed`).
                // The object is the queue's recipient, apart from the event: its target field (+0x28) is not written here
                // (0x00657E40 passes the id to 0x0064ACE0 alone), so an event copied from another keeps its target, as
                // a trap's ENTER does for the creature that stepped in; delivery fills a target of -1 with the receiver
                // (0x006985F0, `events::dispatch`).
                // Left: the game pointer's test (`[g_clientExoApp+0x1AC]`, `JZ` at 0x00657EC1): a script runs inside a
                // loaded module alone, and the world always holds one. The null event, handed on unchecked (0x00657ECA, 0x00657EEC) and run by
                // nothing (`CCObject::RunEventScript` 0x00698960 tests its data): the null handle here is also the one
                // an undefined event variable holds, read as the empty event (`pop_event`). The freed event's
                // destructor (0x00657F18): its drop here.
                let object = m.pop_object()?;
                let e = self.pop_event(m)?;
                let immediate = m.pop_int()? != 0;
                // An id GetGameObjectById does not answer (`JZ` at 0x00657EB1), the party among them (the object array
                // does not hold it, as IsObjectValid finds), has the event freed (0x00657F18): nothing run or queued.
                if self.world.get(object).is_none_or(|o| o.kind == ObjectType::Party) {
                    return Ok(());
                }
                if immediate {
                    self.run_event_script(object, e);
                } else {
                    // The entry's caller is the running script's object (`MOV EDX, [ESI+8]` at 0x00657ED3).
                    self.world.add_event_delta_time_by(m.caller, object, 0, 0, e, None); // CALL 0x00657EDE
                }
            }
            // Event 0x006580D0: handler (DAOLib dev/script_commands)
            EVENT_COMMAND => {
                let kind = m.pop_int()?;
                let mut e = EventData::new(kind);
                e.creator = m.caller;
                let v = self.event_value(e);
                m.push(v);
            }
            // IsEventValid 0x006581B0: handler (DAOLib dev/script_commands)
            IS_EVENT_VALID => {
                let e = self.pop_event(m)?;
                m.push(Value::Int((e.kind != 0).into()));
            }
            // GetCurrentEvent 0x00658210: handler (DAOLib dev/script_commands)
            GET_CURRENT_EVENT => {
                // The running object's own current event (0x00658210: the object by command +8, its event at +0x2A8, an area's at
                // +0x3C4 (0x0065825F), the module's at +0x390), the null event for an object with none or one with no
                // variable table's class (the party, a map or a pin: slot 0x18 null and no area or module type). That
                // null is the pointer itself (EDI zeroed at 0x0065821C, pushed as it is at 0x00658287), not a default
                // event: GetEventInteger answers -1 for it, as for GetLocalEvent's.
                let e = self
                    .world
                    .get(m.caller)
                    .filter(|o| o.kind.has_script_state())
                    .and_then(|o| o.current_event.clone());
                let v = match e {
                    Some(e) => self.event_value(e),
                    None => Value::Engine(Engine { kind: EVENT, id: 0 }),
                };
                m.push(v);
            }
            // GetEventCreator 0x006582A0, GetEventType 0x00658390, GetEventTarget 0x00659030: handler (DAOLib dev/script_commands)
            GET_EVENT_CREATOR | GET_EVENT_TYPE | GET_EVENT_TARGET => {
                let e = self.pop_event(m)?;
                m.push(match command {
                    GET_EVENT_CREATOR => Value::Object(e.creator),
                    GET_EVENT_TYPE => Value::Int(e.kind),
                    _ => Value::Object(e.target),
                });
            }
            // SetEventCreator 0x00658310: the event popped, then the object (StackPopObject 0x00658343, either failure the
            // script's -639); the creator (+0x24) written only on an event that is there (`JZ` at 0x0065834C), and the
            // pointer pushed back as it is (0x00658361): the null event stays null, its creator still -1.
            SET_EVENT_CREATOR => {
                let event = self.pop_event_or_null(m)?;
                let creator = m.pop_object()?;
                let Some(mut e) = event else {
                    m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
                    return Ok(());
                };
                e.creator = creator;
                let v = self.event_value(e);
                m.push(v);
            }
            // SetEventType 0x006583F0: the event popped, then the type (StackPopInteger 0x0065841E, either failure the
            // script's -639); the type (+0x20) written only on an event that is there (`JZ` at 0x0065842C), and the
            // pointer pushed back as it is (0x00658441): the null event stays null, its type still 0.
            SET_EVENT_TYPE => {
                let event = self.pop_event_or_null(m)?;
                let kind = m.pop_int()?;
                let Some(mut e) = event else {
                    m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
                    return Ok(());
                };
                e.kind = kind;
                let v = self.event_value(e);
                m.push(v);
            }
            // GetEventInteger 0x00650740, GetEventFloat 0x00650860, GetEventObject 0x00650990, GetEventString 0x00650AB0: handler (DAOLib dev/script_commands)
            GET_EVENT_INTEGER | GET_EVENT_FLOAT | GET_EVENT_OBJECT | GET_EVENT_STRING => {
                // GetEventInteger (handler 0x00650740) answers -1 for the null event, without reading its array (0x0065077F).
                let integer = command == GET_EVENT_INTEGER;
                let e = self.pop_event_or_null(m)?;
                let index = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                if integer && e.is_none() {
                    m.push(Value::Int(-1));
                    return Ok(());
                }
                let e = e.unwrap_or_else(|| EventData::new(0));
                m.push(match command {
                    GET_EVENT_INTEGER => Value::Int(e.ints.get(index).copied().unwrap_or(0)),
                    GET_EVENT_FLOAT => Value::Float(e.floats.get(index).copied().unwrap_or(0.0)),
                    // GetEventObject (handler 0x00650990, its CALL of CDataArrays::GetObject at 0x006509CF): GetObject answers -1, not
                    // OBJECT_INVALID, for an index outside the list, and the handler pushes it as it is (0x006509DB).
                    GET_EVENT_OBJECT => Value::Object(e.objects.get(index).copied().unwrap_or(u32::MAX)),
                    // GetEventString (handler 0x00650AB0, its CALL of CDataArrays::GetString 0x00A5A2E0 at 0x00650B3A): the
                    // string GetString answers is copied (0x00650B44) and pushed (0x00650B54). Outside the list that is
                    // GetString's own static empty string (`s_emptyString` 0x00C4C12C, freed at exit by 0x00AD93C0), not the
                    // shared s_default (0x00C1D23C) SetEventString(-1) overwrites: always "". Left: the null event, which
                    // the handler hands GetString unchecked (ECX from [ESP+4] at 0x00650B35), a fault in the exe; here
                    // it reads as the empty event.
                    _ => text(e.strings.get(index).cloned().unwrap_or_default()),
                });
            }
            // SetEventFloat 0x006508F0, SetEventObject 0x00650A10, SetEventString 0x00650BC0: handler (DAOLib dev/script_commands)
            SET_EVENT_INTEGER | SET_EVENT_FLOAT | SET_EVENT_OBJECT | SET_EVENT_STRING => {
                // On a copy, pushed back (DAOLib dev/script_commands/events.md: 0x006507C0 and on):
                // the list grown to the index, new slots zero; the object id stored as given. The
                // exe takes the index unsigned: -1 resizes the list to 0, emptying it, and writes
                // the value to a dummy. SetEventFloat, SetEventObject and SetEventString have the same body as
                // SetEventInteger (the setters 0x00A5B7D0, 0x00A5B950 and 0x00A5BA10, events.md); -2 and below
                // ask for ~4G entries, [I] for what follows (an allocation failure).
                // Here -1 empties the list and any lower index changes nothing.
                // SetString's dummy is not a scratch slot: VectorAtOrEmpty 0x004560F0 answers the shared static
                // ECDynArray<ECString>::s_default (0x00C1D23C, `MOV EAX,0xc1d23c` at 0x00456130) and the assignment at
                // 0x00A5BAB5 overwrites it, the empty string every out-of-range read in the exe answers. That write is
                // not ported: only a script passing -1 to SetEventString reaches it (the engine's callers pass fixed
                // indices from 0 up), and Paragon has no such shared default to spoil.
                // SetEventInteger (handler 0x006507C0) leaves the null event as it is: the index and the value are popped
                // (StackPopInteger at 0x006507EE and 0x00650802), SetInteger is skipped (`JZ` at 0x00650810), and the null
                // handle is pushed back, a copy of null being null (CopyGameDefinedStructure 0x00674AF0, type 0).
                if command == SET_EVENT_INTEGER {
                    let event = self.pop_event_or_null(m)?;
                    let index = m.pop_int()?;
                    let value = m.pop_int()?;
                    let Some(mut e) = event else {
                        m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
                        return Ok(());
                    };
                    put(&mut e.ints, index, 0, value);
                    let v = self.event_value(e);
                    m.push(v);
                    return Ok(());
                }
                let mut e = self.pop_event(m)?;
                let index = m.pop_int()?;
                fn put<T: Clone>(list: &mut Vec<T>, index: i32, zero: T, value: T) {
                    let Ok(index) = usize::try_from(index) else {
                        if index == -1 {
                            list.clear();
                        }
                        return;
                    };
                    if list.len() <= index {
                        list.resize(index + 1, zero);
                    }
                    list[index] = value;
                }
                match (command, m.pop()?) {
                    (116, Value::Float(v)) => put(&mut e.floats, index, 0.0, v),
                    (SET_EVENT_OBJECT, Value::Object(v)) => put(&mut e.objects, index, EVENT_OBJECT_FILL, v),
                    (120, Value::String(v)) => put(&mut e.strings, index, String::new(), v.to_string()),
                    (_, v) => return Err(format!("SetEvent ({command}) given {v:?}")),
                }
                let v = self.event_value(e);
                m.push(v);
            }
            HANDLE_EVENT => {
                // HandleEvent (0x006586D0, DAOLib dev/script_commands/events.md and NCS.md): the
                // script is a resource (R"rules_core.ncs"), cut at its first '.'; an empty one takes
                // OBJECT_SELF's own script. The event is handed at once as HandleEvent_String hands
                // it (hand_on: an area's and the module's script run alone; another object's through
                // 0x006985F0, the gate, the target set to self where it is none, the script, then the
                // listeners), not through engineevents.gda. A script not in the install runs nothing
                // and the caller goes on (handle_event).
                // Left: the null event, which the handler hands on unchecked: 0x006985F0 runs nothing for it (`JZ` at
                // 0x00698621) and the area's 0x0067BFB0 and the module's 0x005FE840 read its type through the null
                // pointer (0x0067BFC5, 0x005FE855), a fault. The null handle here is also the one an undefined event
                // variable holds, read as the empty event (`pop_event`), as SignalEvent takes it; the shipped scripts
                // hand on the event GetCurrentEvent gave them inside an event's own script, never null.
                let e = self.pop_event(m)?;
                let name = m.stack_pop_resource()?; // StackPopResource, 0x0065874C
                let caller = m.caller;
                let stem = name.split_once('.').map_or(&*name, |(stem, _)| stem);
                let name = if stem.is_empty() {
                    self.world.get(caller).map(|o| o.script.clone()).unwrap_or_default()
                } else {
                    stem.to_owned()
                };
                // The handler reads no answer from the run: `CCArea::RunEventScript` (the CALL at 0x0065884C),
                // `CCModule::RunEventScript` (0x00658886) and `CCObject::DeliverEventScript` (0x0065880E) return nothing,
                // each dropping `CVirtualMachine::RunScript`'s EAX (0x0067BFDF, 0x005FE86F, 0x006986A0), and HANDLEEVENT
                // answers 0 (`XOR EAX,EAX` at 0x006588BF). A handed script that fails ends alone; this one goes on.
                if let Err(error) = self.hand_on(caller, e, &name) {
                    self.log.push(format!("HandleEvent {name}: {error}"));
                }
            }
            DELAY_EVENT => {
                // DelayEvent (0x00657F30, DAOLib dev/script_commands/events.md): a non-empty scriptname is the
                // event's own script (+0x2C), as given, the one command that gives an event one; its delivery
                // takes engineevents.gda's first, then that one, then the object's (events::event_script).
                // Left: an empty name leaves the event's +0x2C as it was (`JZ` at 0x00658011), and there is never a
                // name there to keep: every event a script holds is a copy, and CScriptEvent_copy (0x0069CB10)
                // constructs +0x2C empty (0x0069CB66) rather than copying it; the name rides the queued entry here
                // (`Queued::script`). The game pointer's test (`[g_clientExoApp+0x1AC]`, `JZ` at 0x0065800A): a script
                // runs inside a loaded module alone, and the world always holds one. The null event, given no name (`JZ` at 0x00658019) and
                // queued unchecked (0x00658063) for nothing to run (`CCObject::RunEventScript` 0x00698960 tests its
                // data): the null handle here is also the one an undefined event variable holds, read as the empty
                // event (`pop_event`), as SignalEvent takes it. The wide string's and the freed event's destructors
                // (0x004C0DB0, the virtual call at 0x00658084, the event's deleting destructor): their drops here.
                let seconds = m.pop_float()?;
                let object = m.pop_object()?;
                let e = self.pop_event(m)?;
                let script = m.pop_string()?;
                let script = (!script.is_empty()).then(|| script.to_string());
                // AddEventDeltaTime even at 0 s: delivered by AIMaster::Update alone, held with the world. The object
                // receives it; the event's own target field is left as it was (see SignalEvent). The delay goes in as the
                // timer's whole days and milliseconds of the seconds (`SecondsToDays` 0x00A35D80, `SecondsToDayMilliseconds`
                // 0x00A35CF0, as DELAYEVENT 0x00657F30 passes them): a negative count is none, the milliseconds truncated, and exactly one day's
                // seconds is one day and no milliseconds (both loops take an equal count off).
                let (days, ms) = (
                    crate::world::state::timer::seconds_to_days(seconds),
                    crate::world::state::timer::seconds_to_day_milliseconds(seconds),
                );
                // An object id that is not a live game object queues nothing and the event is freed (0x00657FFA:
                // GetGameObjectById answers null, 0x00658076); the script name is not assigned either. The party is
                // among them: the object array does not hold it (as IsObjectValid finds).
                if self.world.get(object).is_some_and(|o| o.kind != ObjectType::Party) {
                    // The entry's caller is the running script's object (`MOV ECX, [EBP+8]` at 0x00658064).
                    self.world
                        .add_event_delta_time_by(m.caller, object, days, ms, e, script); // CALL 0x0065806F
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

fn text(s: impl Into<Arc<str>>) -> Value {
    Value::String(s.into())
}

/// A local variable set as the backends' setters do (create 0, 0x00703BF0): the name's record must already be there when
/// `declared_first`; otherwise the name is made. A variable of the five saved types goes in as a setter's store (the changed byte set, [`crate::world::state::script_variables::Vars`]); an event,
/// effect or command variable is not saved.
pub(crate) fn store<T, V: VarTable<T>>(vars: &mut V, name: String, value: T, declared_first: bool) {
    if !declared_first || vars.has(&name) {
        vars.put(name, value);
    }
}

/// A table of local variables `store` writes into.
pub(crate) trait VarTable<T> {
    fn has(&self, name: &str) -> bool;
    fn put(&mut self, name: String, value: T);
}

impl<T> VarTable<T> for std::collections::HashMap<String, T> {
    fn has(&self, name: &str) -> bool {
        self.contains_key(name)
    }
    fn put(&mut self, name: String, value: T) {
        self.insert(name, value);
    }
}

impl<T> VarTable<T> for crate::world::state::script_variables::Vars<T> {
    fn has(&self, name: &str) -> bool {
        self.contains_key(name)
    }
    fn put(&mut self, name: String, value: T) {
        self.insert(name, value);
    }
}

/// FloatToString's widest field (`CMP ECX,0x12 / JG` at 0x006691B4, the 0x12 set at 0x006691C1).
const FLOAT_TO_STRING_MAX_WIDTH: i32 = 18;

/// FloatToString's most decimals (`CMP EAX,0x9 / JG` at 0x006691CE, the 9 set at 0x006691DB).
const FLOAT_TO_STRING_MAX_DECIMALS: i32 = 9;

/// The significant digits the static CRT's `%f` takes of a double before it rounds to the precision asked: `_fltout2`
/// (0x009035F1) asks `$I10_OUTPUT` (0x009071FF) for 17 (under the CRT `__cftof_l` 0x008EF123 that `_vswprintf_p`
/// reaches through `ECString::Format` 0x004C3030); every digit past them prints as '0'.
const CRT_SIGNIFICANT_DIGITS: usize = 17;

/// The float the x87 answers an invalid operation with (0.0 / 0.0): the sign set and the quiet bit alone. Of the NaNs
/// it is the one `$I10_OUTPUT` (0x009071FF) names "1#IND" (the sign and the mantissa 0xC0000000, tested at 0x00907302).
const X87_INDEFINITE: u32 = 0xFFC0_0000;

/// `ScriptCommand::FLOATTOSTRING` (0x00669100): the width clamped to 0..=18 and the decimals to 0..=9 (0x006691B0-0x006691E0),
/// put in the format `%{width}.{decimals:02}f` (0x00B0836C for a width under 10, 0x00B08384 else; `ECString::Format` at
/// 0x00669201) and the float, widened to a double (0x0066921F), written by it (the second Format, 0x00669228).
///
/// That `%f` is the exe's static CRT's (`__cftof_l` 0x008EF123 over `_fltout2` and `__fptostr` 0x00903479), not Rust's:
/// the value is cut to [`CRT_SIGNIFICANT_DIGITS`] significant digits, zeros after them, and rounded at the precision by
/// the next digit alone, 5 or more away from zero, so a tie (0.5 with no decimals, 0.125 with two) rounds up where Rust
/// rounds it to even. The sign is the double's sign bit, so a value that rounds to nothing keeps its '-'. Right-aligned in
/// the width with spaces (no '-' or '0' flag: a width of 0 is "%0.0Nf", the zero flag with no width, which pads nothing).
///
/// An infinity and a NaN go the same way, their digits `$I10_OUTPUT`'s names for them (0x009071FF: "1#INF", "1#IND" for
/// [`X87_INDEFINITE`], "1#QNAN" for any other NaN), so the rounding raises a character of the name where the precision
/// cuts it before a letter: "1.#INF00" with six decimals, "1.#J" with two, "1.$" with one, "1" with none. "1#SNAN" is
/// not reached: the `FLD` of the float (0x00669218) quiets a signalling NaN before the CRT sees it.
///
/// Left: `$I10_OUTPUT`'s 80-bit arithmetic, which can put the 17th digit one off the exactly rounded one written here.
/// It shows only at a magnitude of 1e16 and more, where a script's float is no number a shipped script prints. The -638
/// for a push that fails (0x00669262): `Machine::push` cannot fail. The two format strings (0x006691E9), which spell
/// the same width in one or two digits. The wide strings' constructors and destructors (0x004C0D90, 0x004C0DB0).
fn float_to_string(f: f32, width: i32, decimals: i32) -> String {
    let decimals = decimals.clamp(0, FLOAT_TO_STRING_MAX_DECIMALS) as usize;
    let width = width.clamp(0, FLOAT_TO_STRING_MAX_WIDTH) as usize;
    // `$I10_OUTPUT` (0x009071FF): the significant characters and the decimal point's place (decpt: how many of them
    // stand before it). A non-finite value's are its name's, the point after the '1' (`*fos = 1` at its 0x7FFF exponent).
    let (mantissa, mut decpt): (Vec<u8>, i64) = if f.is_infinite() {
        (b"1#INF".to_vec(), 1)
    } else if f.to_bits() == X87_INDEFINITE {
        (b"1#IND".to_vec(), 1)
    } else if f.is_nan() {
        (b"1#QNAN".to_vec(), 1)
    } else {
        let scientific = format!("{:.*e}", CRT_SIGNIFICANT_DIGITS - 1, f64::from(f).abs());
        let (mantissa, exponent) = scientific.split_once('e').expect("{:e} writes an exponent");
        let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
        let decpt = if digits.iter().all(|&d| d == b'0') {
            0
        } else {
            exponent.parse::<i64>().expect("{:e}'s exponent is an integer") + 1
        };
        (digits, decpt)
    };
    // `__fptostr`: the characters up to the precision's place, padded with '0', the last one raised by one where the
    // next is '5' or more (a '9' raised is '0' and carries).
    let kept = decpt + decimals as i64;
    let at = |i: i64| usize::try_from(i).ok().and_then(|i| mantissa.get(i).copied());
    let mut out: Vec<u8> = (0..kept.max(0)).map(|i| at(i).unwrap_or(b'0')).collect();
    if kept >= 0 && at(kept).is_some_and(|next| next >= b'5') {
        let mut i = out.len();
        loop {
            if i == 0 {
                out.insert(0, b'1');
                decpt += 1;
                break;
            }
            i -= 1;
            if out[i] == b'9' {
                out[i] = b'0';
            } else {
                out[i] += 1;
                break;
            }
        }
    }
    // `_cftof2`: the whole part ("0" for none), then the decimals, zeros before the first digit where decpt < 0.
    let placed = |i: i64| {
        char::from(
            usize::try_from(i)
                .ok()
                .and_then(|i| out.get(i).copied())
                .unwrap_or(b'0'),
        )
    };
    let whole: String = if decpt <= 0 {
        "0".into()
    } else {
        (0..decpt).map(placed).collect()
    };
    let fraction: String = (decpt..decpt + decimals as i64).map(placed).collect();
    let sign = if f.is_sign_negative() { "-" } else { "" };
    let number = if decimals > 0 {
        format!("{sign}{whole}.{fraction}")
    } else {
        format!("{sign}{whole}")
    };
    format!("{number:>width$}")
}

/// The int a string starts with, as `StringToInt` reads it (`wcstol` with base 0, 0x004C0950: strings.rs).
pub(crate) fn leading_int(s: &str) -> i32 {
    crate::scripting::strings::wcstol(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::CHAR_GEN_CLEAR_ABILITY_LIST;
    use crate::scripting::commands::{
        ADD_COMMAND, COMMAND_MOVE_TO_LOCATION, COMMAND_PLAY_ANIMATION, COMMAND_WAIT, DELAY_EVENT,
        DEPRECATED_EXECUTE_SCRIPT, EVENT as EVENT_COMMAND, GET_AREA, GET_ATTACK_TARGET, GET_COMMAND_QUEUE_SIZE,
        GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_TARGET, GET_EVENT_TYPE, GET_LOCAL_FLOAT,
        GET_LOCAL_INT, GET_OBJECT_BY_TAG, GET_TAG, HANDLE_EVENT, HANDLE_EVENT_STRING, INT_TO_STRING, PRINT_OBJECT,
        PRINT_STRING, SET_LOCAL_FLOAT, SET_LOCAL_INT, SIGNAL_EVENT,
    };
    use crate::scripting::events::dispatch;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};

    fn s(text: &str) -> Op {
        Op::Const(Value::String(Arc::from(text)))
    }

    /// A resource constant, as the exe's `StackPopResource` (0x00A2F5F0) wants where a command takes a resource.
    fn r(text: &str) -> Op {
        Op::Const(Value::Resource(Arc::from(text)))
    }

    /// FindOrCreateVariable (0x00703BF0): a record FindVariable (0x00702D50) finds is the one written (`JNZ` at
    /// 0x00703C06 skips the create), whether or not the table may create.
    #[test]
    fn find_or_create_variable_0x00703bf0_writes_a_found_record() {
        for declared_first in [true, false] {
            let mut l = crate::world::state::script_variables::Locals::default();
            l.ints.declare("N".into(), 1);
            store(&mut l.ints, "N".into(), 7, declared_first);
            assert_eq!(l.ints.get("N"), Some(&7));
            assert_eq!(l.ints.len(), 1);
        }
    }

    /// FindOrCreateVariable (0x00703BF0) with create 0 (the setters' `PUSH 0x0`, e.g. 0x0066E520): a name the table
    /// lacks is not made (`JZ` at 0x00703C0C), and the value is dropped.
    #[test]
    fn find_or_create_variable_0x00703bf0_makes_nothing_with_create_0() {
        let mut l = crate::world::state::script_variables::Locals::default();
        store(&mut l.ints, "MISSING".into(), 7, true);
        store(
            &mut l.commands,
            "MISSING".into(),
            crate::game::commands::CommandData::default(),
            true,
        );
        assert!(!l.ints.contains_key("MISSING"));
        assert!(l.commands.is_empty());
    }

    /// FindOrCreateVariable (0x00703BF0) with create set: a name the table lacks is made (CreateVariable 0x00703A00 at
    /// 0x00703C12) and holds the value.
    #[test]
    fn find_or_create_variable_0x00703bf0_makes_a_missing_name_with_create() {
        let mut l = crate::world::state::script_variables::Locals::default();
        store(&mut l.floats, "NEW".into(), 2.5, false);
        assert_eq!(l.floats.get("NEW"), Some(&2.5));
    }

    /// FindOrCreateVariable (0x00703BF0) looks in the table of its type alone (FindVariable 0x00702D50 indexes
    /// this + type * 0x10 at 0x00702D5C): a name declared only as an int is missing for a float, so with create 0 the
    /// float set writes nothing and the int is untouched.
    #[test]
    fn find_or_create_variable_0x00703bf0_finds_by_type_alone() {
        let mut l = crate::world::state::script_variables::Locals::default();
        l.ints.declare("N".into(), 3);
        store(&mut l.floats, "N".into(), 1.5, true);
        assert!(!l.floats.contains_key("N"));
        assert_eq!(l.ints.get("N"), Some(&3));
    }

    #[test]
    fn locals_and_tags() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "bhm100ar", "bhm100ar", world.module(), Vec3::ZERO);
        let templar = world.add(
            ObjectType::Creature,
            "bhm100cr_templar",
            "bhm100cr_templar",
            area,
            Vec3::new(1.0, 2.0, 0.0),
        );
        // SetLocalInt(GetObjectByTag("bhm100cr_templar"), "AMBIENT_SYSTEM_STATE", 3); then print
        // it back, and the templar's tag through OBJECT_SELF. Arguments are pushed last first.
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(3)),
                s("AMBIENT_SYSTEM_STATE"),
                Op::Const(Value::Int(0)),
                s("bhm100cr_templar"),
                Op::Action {
                    command: GET_OBJECT_BY_TAG,
                    args: 2,
                },
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Const(Value::Int(0)),
                s("AMBIENT_SYSTEM_STATE"),
                Op::SelfObject,
                Op::Action {
                    command: GET_LOCAL_INT,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: GET_TAG,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = templar;
        let mut functions = Functions::new(&mut world);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(functions.log, ["3", "bhm100cr_templar"]);
        assert_eq!(world.get(templar).unwrap().locals.ints["AMBIENT_SYSTEM_STATE"], 3);
    }

    /// Runs `GetLocalInt(object, name)` and answers the stack it leaves.
    fn get_local_int(world: &mut World, object: u32, name: &str) -> Vec<Value> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(name),
                Op::Const(Value::Object(object)),
                Op::Action {
                    command: GET_LOCAL_INT,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    /// ForScript_GetLocalInt 0x00702E90: a name in the int table answers its value (+0xC of the variable, 0x00702EA3).
    #[test]
    fn for_script_get_local_int_0x00702e90_answers_the_stored_int() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(c).unwrap().locals.ints.insert("COUNTER".into(), -7);
        assert_eq!(get_local_int(&mut world, c, "COUNTER"), [I(-7)]);
        // The area's table too, as UpdatePortraitsForArea reads AREA_PARTY_CAMP.
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world
            .get_mut(area)
            .unwrap()
            .locals
            .ints
            .insert("AREA_PARTY_CAMP".into(), 1);
        assert_eq!(get_local_int(&mut world, area, "AREA_PARTY_CAMP"), [I(1)]);
    }

    /// A name not in the int table answers 0 (ESI zeroed at 0x00702E98), even where the name is held under another type:
    /// FindVariable searches the type-1 bucket alone (`PUSH 0x1` at 0x00702E95).
    #[test]
    fn for_script_get_local_int_0x00702e90_a_miss_answers_zero_whatever_other_tables_hold() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        assert_eq!(get_local_int(&mut world, c, "NOT_THERE"), [I(0)]);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.insert("SHARED".into(), 2.5);
        l.strings.insert("SHARED".into(), "5".into());
        l.objects.insert("SHARED".into(), 9);
        assert_eq!(get_local_int(&mut world, c, "SHARED"), [I(0)]);
    }

    /// Runs `GetTag(object)` and answers the stack it leaves.
    fn get_tag(world: &mut World, object: Value) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(object),
                Op::Action {
                    command: GET_TAG,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// Runs the ops then `IsObjectValid(object)`, with OBJECT_SELF `caller`, and answers the stack it leaves.
    fn is_object_valid(
        world: &mut World,
        caller: u32,
        mut ops: Vec<Op>,
        object: Value,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        ops.push(Op::Const(object));
        ops.push(Op::Action {
            command: IS_OBJECT_VALID,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// IsObjectValid 0x006593C0: an object whose slot 0x18 cast answers (0x006593FD, called again at 0x00659439) is
    /// valid, its non-zero answer pushed as 1 (0x0065943D-0x00659441).
    #[test]
    fn is_object_valid_0x006593c0_an_object_through_slot_0x18_is_valid() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Store,
            ObjectType::Sound,
        ] {
            let o = world.add(kind, "t", "r", area, Vec3::ZERO);
            assert_eq!(
                is_object_valid(&mut world, o, vec![], O(o)).unwrap(),
                [I(1)],
                "{kind:?}"
            );
        }
    }

    /// An area (type byte 4, slot 8) and the module (type byte 3, slot 0x1C) are valid (0x0065940D-0x00659421).
    #[test]
    fn is_object_valid_0x006593c0_an_area_and_the_module_are_valid() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(area)).unwrap(), [I(1)]);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(module)).unwrap(), [I(1)]);
    }

    /// A world map (type byte 0x13, slot 0x48) and a pin (type byte 0x11, slot 0x4C) are valid (0x00659423-0x00659434),
    /// though they hold no script variables.
    #[test]
    fn is_object_valid_0x006593c0_a_world_map_and_a_pin_are_valid() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(map)).unwrap(), [I(1)]);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(pin)).unwrap(), [I(1)]);
    }

    /// The party has no slot 0x18 and none of the four type bytes: 0 (`JNZ 0x00659443` at 0x00659430, ESI still 0).
    #[test]
    fn is_object_valid_0x006593c0_the_party_is_not_valid() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let party = world.party();
        assert_eq!(is_object_valid(&mut world, area, vec![], O(party)).unwrap(), [I(0)]);
    }

    /// An id GetGameObjectById does not answer pushes 0 (`JZ 0x00659443` at 0x006593F4, ESI zeroed at 0x006593E9):
    /// OBJECT_INVALID, an id never made, and an object destroyed.
    #[test]
    fn is_object_valid_0x006593c0_an_id_not_there_is_not_valid() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(
            is_object_valid(&mut world, area, vec![], O(OBJECT_INVALID)).unwrap(),
            [I(0)]
        );
        assert_eq!(is_object_valid(&mut world, area, vec![], O(c + 1000)).unwrap(), [I(0)]);
        world.destroy(c);
        assert_eq!(is_object_valid(&mut world, area, vec![], O(c)).unwrap(), [I(0)]);
    }

    /// An object whose destroy is pending is still in the object array: valid in the script that destroyed it, and
    /// not once the destroy has been carried out.
    #[test]
    fn is_object_valid_0x006593c0_a_pending_destroy_stays_valid_until_carried_out() {
        use crate::scripting::commands::DESTROY_OBJECT;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let destroy = vec![
            Op::Const(I(0)),
            Op::Const(O(p)),
            Op::Action {
                command: DESTROY_OBJECT,
                args: 2,
            },
        ];
        assert_eq!(is_object_valid(&mut world, p, destroy, O(p)).unwrap(), [I(1)]);
        world.next_due();
        assert!(world.get(p).is_none());
        assert_eq!(is_object_valid(&mut world, area, vec![], O(p)).unwrap(), [I(0)]);
    }

    /// A value that is not an object fails StackPopObject and the script (-639, 0x006593D4): nothing is pushed.
    #[test]
    fn is_object_valid_0x006593c0_a_non_object_fails_the_script() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        assert!(is_object_valid(&mut world, area, vec![], I(area as i32)).is_err());
        assert!(is_object_valid(&mut world, area, vec![], F(1.0)).is_err());
    }

    /// Runs `GetObjectType(object)` and answers the stack it leaves.
    fn get_object_type(world: &mut World, object: Value) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(object),
                Op::Action {
                    command: GET_OBJECT_TYPE,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// GetObjectType 0x00659470: a found object pushes 1 << (its type byte at +0x14, minus 1) (0x006594AB-0x006594B7),
    /// its OBJECT_TYPE_* mask.
    #[test]
    fn get_object_type_0x00659470_an_object_pushes_its_type_mask() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for (kind, mask) in [
            (ObjectType::Store, 16),
            (ObjectType::Creature, 32),
            (ObjectType::Item, 64),
            (ObjectType::Trigger, 128),
            (ObjectType::Placeable, 512),
            (ObjectType::Waypoint, 4096),
            (ObjectType::Sound, 16384),
        ] {
            let o = world.add(kind, "t", "r", area, Vec3::ZERO);
            assert_eq!(get_object_type(&mut world, O(o)).unwrap(), [I(mask)], "{kind:?}");
        }
    }

    /// The module (type byte 3) and an area (4) are found too: OBJECT_TYPE_MODULE 4 and OBJECT_TYPE_AREA 8.
    #[test]
    fn get_object_type_0x00659470_the_module_and_an_area_push_their_masks() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        assert_eq!(get_object_type(&mut world, O(module)).unwrap(), [I(4)]);
        assert_eq!(get_object_type(&mut world, O(area)).unwrap(), [I(8)]);
    }

    /// A pin (type byte 0x11) pushes 1 << 16 and a world map (0x13) 1 << 18.
    #[test]
    fn get_object_type_0x00659470_a_pin_and_a_world_map_push_their_masks() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        assert_eq!(get_object_type(&mut world, O(pin)).unwrap(), [I(65536)]);
        assert_eq!(get_object_type(&mut world, O(map)).unwrap(), [I(262144)]);
    }

    /// An id GetGameObjectById does not answer pushes 0 (`JZ` at 0x006594A9, ESI zeroed at 0x006594A0): OBJECT_INVALID,
    /// an id never made, an object destroyed.
    #[test]
    fn get_object_type_0x00659470_an_id_not_there_pushes_0() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(get_object_type(&mut world, O(OBJECT_INVALID)).unwrap(), [I(0)]);
        assert_eq!(get_object_type(&mut world, O(c + 1000)).unwrap(), [I(0)]);
        world.destroy(c);
        assert_eq!(get_object_type(&mut world, O(c)).unwrap(), [I(0)]);
    }

    /// A value that is not an object fails StackPopObject and the script (-639, 0x0065948C).
    #[test]
    fn get_object_type_0x00659470_a_non_object_fails_the_script() {
        let mut world = World::default();
        assert!(get_object_type(&mut world, I(1)).is_err());
        assert!(get_object_type(&mut world, F(1.0)).is_err());
    }

    fn string(t: &str) -> Vec<Value> {
        vec![Value::String(Arc::from(t))]
    }

    /// Runs `GetResRef(object)` and answers the stack it leaves.
    fn get_res_ref(world: &mut World, object: Value) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(object),
                Op::Action {
                    command: GET_RES_REF,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// GetResRef 0x006594E0: an object through slot 0x18 pushes the wide string at +0x1CC (0x00659595), the resref it was
    /// loaded from, as stored.
    #[test]
    fn get_res_ref_0x006594e0_an_object_answers_its_resref() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Store,
            ObjectType::Sound,
        ] {
            let o = world.add(kind, "tag", "Gen_Res01", area, Vec3::ZERO);
            assert_eq!(get_res_ref(&mut world, O(o)).unwrap(), string("Gen_Res01"), "{kind:?}");
        }
    }

    /// A pooled creature's string at +0x1CC is its pool's resource as CreatePoolCreatures gave it, extension and all: that
    /// is what GetResRef pushes (0x00659595).
    #[test]
    fn get_res_ref_0x006594e0_a_pooled_creature_answers_its_pools_resource() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "res", area, Vec3::ZERO);
        world.get_mut(c).unwrap().creature.pool = Some(crate::world::pool::PoolRef {
            name: "wolf.utc".into(),
            available: false,
        });
        assert_eq!(get_res_ref(&mut world, O(c)).unwrap(), string("wolf.utc"));
    }

    /// An area (type byte 4) pushes its own ResRef, through slot 8 (+0x80, 0x006595B9), not its tag.
    #[test]
    fn get_res_ref_0x006594e0_an_area_answers_its_resref() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "camp_tag", "camp_res", world.module(), Vec3::ZERO);
        assert_eq!(get_res_ref(&mut world, O(area)).unwrap(), string("camp_res"));
    }

    /// The module (type byte 3) pushes its own ResRef, through slot 0x1C (+0x80, 0x006595F5).
    #[test]
    fn get_res_ref_0x006594e0_the_module_answers_its_resref() {
        let mut world = World::default();
        let module = world.module();
        world.get_mut(module).unwrap().resref = "single player".into();
        assert_eq!(get_res_ref(&mut world, O(module)).unwrap(), string("single player"));
    }

    /// An object with no slot 0x18 and a type byte other than 4 or 3, a world map (0x13) or a pin (0x11), pushes the empty
    /// string (`JNZ 0x00659641` at 0x006595EA), whatever it was made from.
    #[test]
    fn get_res_ref_0x006594e0_a_world_map_and_a_pin_answer_empty() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "world_map", area, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "map_pin", area, Vec3::ZERO);
        assert_eq!(get_res_ref(&mut world, O(map)).unwrap(), string(""));
        assert_eq!(get_res_ref(&mut world, O(pin)).unwrap(), string(""));
    }

    /// An id GetGameObjectById does not answer pushes the empty string (`JZ 0x00659641` at 0x00659579): OBJECT_INVALID,
    /// an id never made, an object destroyed.
    #[test]
    fn get_res_ref_0x006594e0_an_id_not_there_answers_empty() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "res", area, Vec3::ZERO);
        assert_eq!(get_res_ref(&mut world, O(OBJECT_INVALID)).unwrap(), string(""));
        assert_eq!(get_res_ref(&mut world, O(c + 1000)).unwrap(), string(""));
        world.destroy(c);
        assert_eq!(get_res_ref(&mut world, O(c)).unwrap(), string(""));
    }

    /// A value that is not an object fails StackPopObject and the script (-639, 0x0065955B).
    #[test]
    fn get_res_ref_0x006594e0_a_non_object_fails_the_script() {
        let mut world = World::default();
        assert!(get_res_ref(&mut world, I(1)).is_err());
        assert!(get_res_ref(&mut world, Value::String(Arc::from("res"))).is_err());
    }

    /// GetTag 0x006596A0: an object through slot 0x18 answers its tag (+0xB8, 0x0065973B), as stored.
    #[test]
    fn get_tag_0x006596a0_an_object_answers_its_tag() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Waypoint,
        ] {
            let o = world.add(kind, "Gate_Guard", "res", area, Vec3::ZERO);
            assert_eq!(
                get_tag(&mut world, Value::Object(o)).unwrap(),
                string("Gate_Guard"),
                "{kind:?}"
            );
        }
    }

    /// An area (type byte 4) answers its tag (+0x180, 0x00659752).
    #[test]
    fn get_tag_0x006596a0_an_area_answers_its_tag() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "camp_area", "camp", world.module(), Vec3::ZERO);
        assert_eq!(get_tag(&mut world, Value::Object(area)).unwrap(), string("camp_area"));
    }

    /// The module (type byte 3) answers its tag (+0x24C, 0x00659766).
    #[test]
    fn get_tag_0x006596a0_the_module_answers_its_tag() {
        let mut world = World::default();
        let module = world.module();
        world.get_mut(module).unwrap().tag = "my_module".into();
        assert_eq!(get_tag(&mut world, Value::Object(module)).unwrap(), string("my_module"));
    }

    /// A world map's pin (type byte 0x11) answers its tag (+0x130, 0x0065977A).
    #[test]
    fn get_tag_0x006596a0_a_map_pin_answers_its_tag() {
        let mut world = World::default();
        let pin = world.add(
            ObjectType::MapPatch,
            "pin_lothering",
            "pin_lothering",
            world.module(),
            Vec3::ZERO,
        );
        assert_eq!(
            get_tag(&mut world, Value::Object(pin)).unwrap(),
            string("pin_lothering")
        );
    }

    /// The party (no slot 0x18, none of the type bytes 4, 3, 0x11) answers the empty string (0x0065976F), whatever it holds.
    #[test]
    fn get_tag_0x006596a0_the_party_answers_empty() {
        let mut world = World::default();
        let party = world.add(ObjectType::Party, "party_tag", "party_tag", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(get_tag(&mut world, Value::Object(party)).unwrap(), string(""));
    }

    /// A world map (OBJECT_TYPE_MAP, no slot 0x18, type 19) answers the empty string (0x0065976F), not its tag.
    #[test]
    fn get_tag_0x006596a0_a_world_map_answers_empty() {
        let mut world = World::default();
        let map = world.add(ObjectType::Map, "wm_wow", "wm_wow", world.module(), Vec3::ZERO);
        assert_eq!(get_tag(&mut world, Value::Object(map)).unwrap(), string(""));
    }

    /// An id that names no object (0x00659723) answers the empty string, OBJECT_INVALID too.
    #[test]
    fn get_tag_0x006596a0_no_object_answers_empty() {
        let mut world = World::default();
        assert_eq!(get_tag(&mut world, Value::Object(OBJECT_INVALID)).unwrap(), string(""));
        assert_eq!(get_tag(&mut world, Value::Object(0x7777)).unwrap(), string(""));
    }

    /// One object popped, one string pushed (0x006596EB, 0x0065979A), nothing else left; a non-object argument fails the pop.
    #[test]
    fn get_tag_0x006596a0_pops_one_object_and_pushes_one_string() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "MixedCase", "r", world.module(), Vec3::ZERO);
        assert_eq!(get_tag(&mut world, Value::Object(c)).unwrap(), string("MixedCase"));
        assert!(get_tag(&mut world, Value::Int(1)).is_err());
    }

    /// Runs the ops then `IsPackageLoaded` with `args` arguments, the world's package list `packages`; the stack left.
    fn is_package_loaded(
        packages: &[&str],
        mut ops: Vec<Op>,
        args: u8,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let mut world = World::default();
        world.set_packages(packages.iter().map(|p| (*p).to_owned()));
        ops.push(Op::Action {
            command: IS_PACKAGE_LOADED,
            args,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(&mut world))?;
        Ok(machine.stack().to_vec())
    }

    /// ISPACKAGELOADED 0x006657B0: a listed package pushes 1 (0x00665837, 0x00665841).
    #[test]
    fn is_package_loaded_0x006657b0_a_listed_package_pushes_1() {
        let stack = is_package_loaded(&["alpha", "beta"], vec![s("beta")], 1).unwrap();
        assert_eq!(stack, [Value::Int(1)]);
    }

    /// A name not listed, or any name with no list, pushes 0 (ESI zeroed at 0x006657F2).
    #[test]
    fn is_package_loaded_0x006657b0_an_unlisted_name_pushes_0() {
        assert_eq!(
            is_package_loaded(&["alpha"], vec![s("gamma")], 1).unwrap(),
            [Value::Int(0)]
        );
        assert_eq!(is_package_loaded(&[], vec![s("alpha")], 1).unwrap(), [Value::Int(0)]);
        assert_eq!(is_package_loaded(&[], vec![s("")], 1).unwrap(), [Value::Int(0)]);
    }

    /// The name is matched as IsPackageLoaded (0x005FBC10) matches it: in any ASCII case, whole.
    #[test]
    fn is_package_loaded_0x006657b0_matches_in_any_ascii_case() {
        assert_eq!(
            is_package_loaded(&["Core_EP1"], vec![s("CORE_ep1")], 1).unwrap(),
            [Value::Int(1)]
        );
        assert_eq!(
            is_package_loaded(&["Core_EP1"], vec![s("core")], 1).unwrap(),
            [Value::Int(0)]
        );
    }

    /// One string popped whatever the count (0x006657F9, no argc read), one int pushed: what lay under it stays.
    #[test]
    fn is_package_loaded_0x006657b0_pops_one_string_and_pushes_one_int() {
        let ops = vec![Op::Const(Value::Int(7)), s("other"), s("alpha")];
        let stack = is_package_loaded(&["alpha"], ops.clone(), 1).unwrap();
        assert_eq!(stack, [Value::Int(7), Value::String(Arc::from("other")), Value::Int(1)]);
        let stack = is_package_loaded(&["alpha"], ops, 2).unwrap();
        assert_eq!(stack, [Value::Int(7), Value::String(Arc::from("other")), Value::Int(1)]);
    }

    /// A top of stack that is not a string fails the pop (0x00665800, -639 at 0x00665813) and pushes nothing.
    #[test]
    fn is_package_loaded_0x006657b0_a_non_string_fails() {
        assert!(is_package_loaded(&["alpha"], vec![Op::Const(Value::Int(1))], 1).is_err());
    }

    /// Runs `SetEventObject(start, index, value)` and answers the event it pushes back.
    fn set_event_object(start: EventData, index: i32, value: u32) -> EventData {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(start));
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Object(value)),
                Op::Const(Value::Int(index)),
                Op::Const(Value::Engine(Engine { kind: EVENT, id })),
                Op::Action {
                    command: SET_EVENT_OBJECT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        let [Value::Engine(Engine { id, .. })] = machine.stack() else {
            panic!("one event pushed: {:?}", machine.stack());
        };
        match world.engine(*id) {
            Some(EngineData::Event(e)) => e.clone(),
            other => panic!("no event: {other:?}"),
        }
    }

    fn with_objects(objects: &[u32]) -> EventData {
        let mut e = EventData::new(5);
        e.objects = objects.to_vec();
        e
    }

    /// CDataArrays::SetObject 0x00A5B950: an index inside the list overwrites its slot, the length kept (0x00A5B9C9).
    #[test]
    fn set_object_0x00a5b950_overwrites_a_slot_inside() {
        let e = set_event_object(with_objects(&[10, 11, 12]), 1, 99);
        assert_eq!(e.objects, [10, 99, 12]);
    }

    /// An index at or past the end grows the list to index + 1 (resize at 0x00A5B9CF) and stores the value there.
    #[test]
    fn set_object_0x00a5b950_grows_to_the_index() {
        let e = set_event_object(with_objects(&[10, 11]), 2, 99);
        assert_eq!(e.objects, [10, 11, 99]);
    }

    /// The slots the growth adds before the index hold 0 (`resize` value-initialises), not OBJECT_INVALID.
    #[test]
    fn set_object_0x00a5b950_fills_the_gap_with_0() {
        let e = set_event_object(with_objects(&[10]), 4, 99);
        assert_eq!(
            e.objects,
            [10, EVENT_OBJECT_FILL, EVENT_OBJECT_FILL, EVENT_OBJECT_FILL, 99]
        );
        assert_eq!(EVENT_OBJECT_FILL, 0);
        assert_ne!(e.objects[1], OBJECT_INVALID);
    }

    /// An event with no object list (+0x10 null, 0x00A5B975) gets one: index 0 gives a one-entry list.
    #[test]
    fn set_object_0x00a5b950_makes_the_list_of_an_empty_event() {
        let e = set_event_object(EventData::new(5), 0, 42);
        assert_eq!(e.objects, [42]);
    }

    /// The id is stored as given, unchecked (0x00A5B9F8): OBJECT_INVALID and an id of no object alike.
    #[test]
    fn set_object_0x00a5b950_stores_the_id_as_given() {
        assert_eq!(
            set_event_object(EventData::new(5), 0, OBJECT_INVALID).objects,
            [OBJECT_INVALID]
        );
        assert_eq!(
            set_event_object(EventData::new(5), 0, 0x1234_5678).objects,
            [0x1234_5678]
        );
    }

    /// Index -1 resizes to 0, emptying the list, and the value goes to the static dummy (0x00A5B9EF).
    #[test]
    fn set_object_0x00a5b950_index_minus_one_empties_the_list() {
        let e = set_event_object(with_objects(&[10, 11, 12]), -1, 99);
        assert!(e.objects.is_empty());
    }

    /// Only the object list is written: the event's kind, creator, target and other lists stay.
    #[test]
    fn set_object_0x00a5b950_touches_only_the_object_list() {
        let mut start = with_objects(&[10]);
        start.ints = vec![1, 2];
        start.floats = vec![0.5];
        start.strings = vec!["s".into()];
        start.creator = 7;
        start.target = 8;
        let e = set_event_object(start.clone(), 3, 99);
        assert_eq!(e.kind, start.kind);
        assert_eq!(e.creator, start.creator);
        assert_eq!(e.target, start.target);
        assert_eq!(e.ints, start.ints);
        assert_eq!(e.floats, start.floats);
        assert_eq!(e.strings, start.strings);
    }

    /// `ScriptCommand::SETEVENTOBJECT` (0x00650A10) run with these cells, the first on top.
    fn set_event_object_cells(
        world: &mut World,
        cells: &[Value],
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_EVENT_OBJECT,
            args: 3,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// SETEVENTOBJECT 0x00650A10 pops the event (0x00650A1F), the index (0x00650A3E), then the object (0x00650A52): a
    /// cell of the wrong type in any of the three fails the command (-639, 0x00650A28).
    #[test]
    fn set_event_object_0x00650a10_a_failed_pop_fails_the_command() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(with_objects(&[10])));
        let e = Value::Engine(Engine { kind: EVENT, id });
        assert!(set_event_object_cells(&mut world, &[e.clone(), Value::Int(0), Value::Object(7)]).is_ok());
        assert!(set_event_object_cells(&mut world, &[Value::Int(0), Value::Int(0), Value::Object(7)]).is_err());
        assert!(set_event_object_cells(&mut world, &[e.clone(), Value::Float(0.0), Value::Object(7)]).is_err());
        assert!(set_event_object_cells(&mut world, &[e, Value::Int(0), Value::Int(7)]).is_err());
    }

    /// SETEVENTOBJECT 0x00650A10 writes its popped copy and pushes that (0x00650A7A): the event the script passed in
    /// keeps its objects, and the pushed one is a different event.
    #[test]
    fn set_event_object_0x00650a10_leaves_the_event_passed_in() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(with_objects(&[10, 11])));
        let e = Value::Engine(Engine { kind: EVENT, id });
        let stack = set_event_object_cells(&mut world, &[e, Value::Int(0), Value::Object(99)]).unwrap();
        let [Value::Engine(Engine { kind, id: pushed })] = stack.as_slice() else {
            panic!("one event pushed: {stack:?}");
        };
        assert_eq!(*kind, EVENT);
        match world.engine(id) {
            Some(EngineData::Event(old)) => assert_eq!(old.objects, [10, 11]),
            other => panic!("no event: {other:?}"),
        }
        match world.engine(*pushed) {
            Some(EngineData::Event(new)) => assert_eq!(new.objects, [99, 11]),
            other => panic!("no event: {other:?}"),
        }
    }

    /// Runs `SetEventString(start, index, value)` and answers the event it pushes back.
    fn set_event_string(start: EventData, index: i32, value: &str) -> EventData {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(start));
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(value),
                Op::Const(Value::Int(index)),
                Op::Const(Value::Engine(Engine { kind: EVENT, id })),
                Op::Action {
                    command: SET_EVENT_STRING,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        let [Value::Engine(Engine { id, .. })] = machine.stack() else {
            panic!("one event pushed: {:?}", machine.stack());
        };
        match world.engine(*id) {
            Some(EngineData::Event(e)) => e.clone(),
            other => panic!("no event: {other:?}"),
        }
    }

    fn with_strings(strings: &[&str]) -> EventData {
        let mut e = EventData::new(5);
        e.strings = strings.iter().map(|s| s.to_string()).collect();
        e
    }

    /// CDataArrays::SetString 0x00A5BA10: an index at or past the end grows the list to exactly index + 1 (`JC` at
    /// 0x00A5BA9A, resize at 0x00A5BAA0) and the string is stored there.
    #[test]
    fn set_string_0x00a5ba10_grows_to_the_index() {
        let e = set_event_string(with_strings(&["a", "b"]), 2, "c");
        assert_eq!(e.strings, ["a", "b", "c"]);
        let e = set_event_string(EventData::new(5), 0, "x");
        assert_eq!(e.strings, ["x"]);
    }

    /// The slots the growth adds before the index are empty strings (`resize` 0x00616F20 value-initialises them).
    #[test]
    fn set_string_0x00a5ba10_fills_the_gap_with_empty_strings() {
        let e = set_event_string(with_strings(&["a"]), 3, "d");
        assert_eq!(e.strings, ["a", "", "", "d"]);
    }

    /// An index inside the list overwrites that entry alone, the length and the others kept (no resize, 0x00A5BAA5).
    #[test]
    fn set_string_0x00a5ba10_overwrites_a_slot_inside() {
        let e = set_event_string(with_strings(&["a", "b", "c"]), 1, "z");
        assert_eq!(e.strings, ["a", "z", "c"]);
        let e = set_event_string(with_strings(&["a", "b", "c"]), 2, "");
        assert_eq!(e.strings, ["a", "b", ""]);
    }

    /// Index -1, unsigned, makes index + 1 wrap to 0: the resize empties the list and the string is not in it.
    #[test]
    fn set_string_0x00a5ba10_index_minus_one_empties_the_list() {
        let e = set_event_string(with_strings(&["a", "b"]), -1, "z");
        assert!(e.strings.is_empty());
    }

    /// GetEventString reads back, from the event SetEventString pushed, the string written and an empty string for a
    /// slot the growth added.
    #[test]
    fn set_string_0x00a5ba10_reads_back_through_get_event_string() {
        fn read_after_set(read: i32) -> Vec<Value> {
            let mut world = World::default();
            let id = world.keep(EngineData::Event(EventData::new(5)));
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    // GetEventString pops the event, then the index: the index lies under SetEventString's result.
                    Op::Const(Value::Int(read)),
                    s("v"),
                    Op::Const(Value::Int(2)),
                    Op::Const(Value::Engine(Engine { kind: EVENT, id })),
                    Op::Action {
                        command: SET_EVENT_STRING,
                        args: 3,
                    },
                    Op::Action {
                        command: GET_EVENT_STRING,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.run(&script, &mut Functions::new(&mut world)).unwrap();
            machine.stack().to_vec()
        }
        assert_eq!(read_after_set(2), [Value::String(Arc::from("v"))]);
        assert_eq!(read_after_set(0), [Value::String(Arc::from(""))]);
    }

    /// SETEVENTSTRING 0x00650BC0 writes the string list alone: the pushed event keeps the kind, creator, target and the
    /// other lists (SetString 0x00A5BA10 touches +0x14 only).
    #[test]
    fn set_event_string_0x00650bc0_touches_only_the_string_list() {
        let mut start = with_strings(&["a"]);
        start.ints = vec![1, 2];
        start.floats = vec![0.5];
        start.objects = vec![9];
        start.creator = 7;
        start.target = 8;
        let e = set_event_string(start.clone(), 2, "c");
        assert_eq!(e.strings, ["a", "", "c"]);
        assert_eq!(e.kind, start.kind);
        assert_eq!(e.creator, start.creator);
        assert_eq!(e.target, start.target);
        assert_eq!(e.ints, start.ints);
        assert_eq!(e.floats, start.floats);
        assert_eq!(e.objects, start.objects);
    }

    /// `ScriptCommand::SETEVENTSTRING` (0x00650BC0) run with these cells, the first on top.
    fn set_event_string_cells(
        world: &mut World,
        cells: &[Value],
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_EVENT_STRING,
            args: 3,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// SETEVENTSTRING 0x00650BC0 pops the event (0x00650C0C), the index (0x00650C3B), then the string (0x00650C4F): a
    /// cell of the wrong type in any of the three fails the command (-639, 0x00650C26).
    #[test]
    fn set_event_string_0x00650bc0_a_failed_pop_fails_the_command() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(with_strings(&["a"])));
        let e = Value::Engine(Engine { kind: EVENT, id });
        let v = Value::String(Arc::from("v"));
        assert!(set_event_string_cells(&mut world, &[e.clone(), Value::Int(0), v.clone()]).is_ok());
        assert!(set_event_string_cells(&mut world, &[Value::Int(0), Value::Int(0), v.clone()]).is_err());
        assert!(set_event_string_cells(&mut world, &[e.clone(), Value::Float(0.0), v]).is_err());
        assert!(set_event_string_cells(&mut world, &[e, Value::Int(0), Value::Int(7)]).is_err());
    }

    /// SETEVENTSTRING 0x00650BC0 writes its popped copy and pushes that (0x00650C78): the event the script passed in
    /// keeps its strings, and the pushed one is a different event.
    #[test]
    fn set_event_string_0x00650bc0_leaves_the_event_passed_in() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(with_strings(&["a", "b"])));
        let e = Value::Engine(Engine { kind: EVENT, id });
        let stack = set_event_string_cells(&mut world, &[e, Value::Int(0), Value::String(Arc::from("z"))]).unwrap();
        let [Value::Engine(Engine { kind, id: pushed })] = stack.as_slice() else {
            panic!("one event pushed: {stack:?}");
        };
        assert_eq!(*kind, EVENT);
        match world.engine(id) {
            Some(EngineData::Event(old)) => assert_eq!(old.strings, ["a", "b"]),
            other => panic!("no event: {other:?}"),
        }
        match world.engine(*pushed) {
            Some(EngineData::Event(new)) => assert_eq!(new.strings, ["z", "b"]),
            other => panic!("no event: {other:?}"),
        }
    }

    #[test]
    fn a_wrong_argument_count_is_an_error() {
        let mut world = World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s("hello"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let error = Machine::default()
            .run(&script, &mut Functions::new(&mut world))
            .unwrap_err();
        assert!(error.what.contains("takes 2"), "{error}");
    }

    /// Scripts by name, from a table.
    struct Table(std::collections::HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    #[test]
    fn events_queued_delayed_and_handled() {
        let mut world = World::default();
        let creature = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "creature_core".into();
        // creature_core: print the event's type, then pass it to rules_core.
        let creature_core = Script::assemble(
            "creature_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                r("rules_core"),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: HANDLE_EVENT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        // rules_core: print the event's integer 0, and on a spawn (3) signal itself event 1001
        // with DelayEvent 2 s later.
        let rules_core = Script::assemble(
            "rules_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Const(Value::Int(3)),
                Op::Equal(crate::scripting::machine::Pair::IntInt),
                Op::Jz(34), // over the DelayEvent call to the RETN: 4 + 6 + 5 + 2 + 6 + 5 bytes after its own 6
                s(""),
                Op::Const(Value::Int(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::SelfObject,
                Op::Const(Value::Float(2.0)),
                Op::Action {
                    command: DELAY_EVENT,
                    args: 4,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table(
            [("creature_core", creature_core), ("rules_core", rules_core)]
                .into_iter()
                .map(|(n, s)| (n.to_owned(), Arc::new(s)))
                .collect(),
        );
        let mut spawn = EventData::new(3);
        spawn.target = creature;
        spawn.ints = vec![7];
        world.queue(Queued {
            at: 0.0,
            event: spawn,
            script: None,
        });
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(done.log, ["3", "7"]);
        assert_eq!(world.waiting(), 1);
        // Not yet due; then due two seconds on.
        assert!(dispatch(&mut world, &mut scripts, None).ran.is_empty());
        world.now = 2.0;
        let done = dispatch(&mut world, &mut scripts, None);
        assert_eq!(done.log, ["1001", "0"]);
        assert_eq!(world.waiting(), 0);
    }

    /// The receiver's script for the SignalEvent tests, "recv": SetLocalInt(OBJECT_SELF, "GOT", GetEventType(GetCurrentEvent())).
    fn signal_scripts() -> Table {
        let recv = Script::assemble(
            "recv",
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                s("GOT"),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        );
        Table([("recv".to_owned(), Arc::new(recv))].into_iter().collect())
    }

    /// Runs, as the module, `F(1.5)` pushed first, then `SignalEvent(receiver, Event(kind), immediate)` (with `immediate`
    /// left off the call where it is `None`), then `GetLocalInt(receiver, "GOT")`; the stack it leaves.
    fn run_signal(
        world: &mut World,
        scripts: &mut Table,
        receiver: u32,
        kind: i32,
        immediate: Option<i32>,
    ) -> Vec<Value> {
        let mut ops = vec![Op::Const(F(1.5))];
        if let Some(i) = immediate {
            ops.push(Op::Const(I(i)));
        }
        ops.extend([
            Op::Const(I(kind)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Const(O(receiver)),
            Op::Action {
                command: SIGNAL_EVENT,
                args: if immediate.is_some() { 3 } else { 2 },
            },
            s("GOT"),
            Op::Const(O(receiver)),
            Op::Action {
                command: GET_LOCAL_INT,
                args: 2,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = Functions::new(world);
        f.scripts = Some(scripts);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// A creature in an area whose script is "recv".
    fn signal_receiver(world: &mut World) -> u32 {
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().script = "recv".into();
        c
    }

    /// SignalEvent (0x00657E40): with bProcessImmediate the event is delivered at once (AIMaster::DeliverNow at
    /// 0x00657EFC): the receiver's script has run when the calling script reads its local, and nothing is queued.
    #[test]
    fn signal_event_0x00657e40_delivers_at_once_when_immediate() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(run_signal(&mut world, &mut scripts, c, 5, Some(1)), [F(1.5), I(5)]);
        assert_eq!(world.waiting(), 0);
    }

    /// SignalEvent (0x00657E40): without bProcessImmediate the event is queued with no delay (AddEventDeltaTime(0, 0) at
    /// 0x00657EDE): the calling script goes on first, the receiver's script running at the next drain.
    #[test]
    fn signal_event_0x00657e40_queues_when_not_immediate() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(run_signal(&mut world, &mut scripts, c, 5, Some(0)), [F(1.5), I(0)]);
        assert_eq!(world.waiting(), 1);
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(world.waiting(), 0);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
    }

    /// SignalEvent (0x00657E40): bProcessImmediate is popped for more than 2 arguments alone (`CMP argc,2 / JLE` at
    /// 0x00657E84), else 0 (0x00657E51): a call of 2 queues the event and leaves the cell under its arguments.
    #[test]
    fn signal_event_0x00657e40_takes_bprocessimmediate_as_0_for_two_arguments() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(run_signal(&mut world, &mut scripts, c, 5, None), [F(1.5), I(0)]);
        assert_eq!(world.waiting(), 1);
        dispatch(&mut world, &mut scripts, None);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
    }

    /// SignalEvent (0x00657E40): an id GetGameObjectById does not answer (`JZ` at 0x00657EB1), the party among them, has
    /// the event freed (0x00657F18): nothing run, nothing queued, immediate or not.
    #[test]
    fn signal_event_0x00657e40_does_nothing_for_an_id_not_found_or_the_party() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let party = world.party();
        world.get_mut(party).unwrap().script = "recv".into();
        for o in [0xDEAD, OBJECT_INVALID, party] {
            for immediate in [0, 1] {
                run_signal(&mut world, &mut scripts, o, 5, Some(immediate));
                assert_eq!(world.waiting(), 0, "{o:x} {immediate}");
            }
        }
        assert!(dispatch(&mut world, &mut scripts, None).ran.is_empty());
        assert!(world.get(party).unwrap().locals.ints.get("GOT").is_none());
    }

    /// SignalEvent (0x00657E40): a world map and a pin are found but have no event handler (AIMaster::ProcessEvent
    /// 0x0064A8C0): the event is freed and no script runs, immediate or queued.
    #[test]
    fn signal_event_0x00657e40_runs_nothing_for_a_map_or_a_pin() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let module = world.module();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [map, pin] {
            world.get_mut(o).unwrap().script = "recv".into();
            for immediate in [0, 1] {
                run_signal(&mut world, &mut scripts, o, 5, Some(immediate));
            }
        }
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(!done.ran.iter().any(|r| r.0 == "recv"), "{:?}", done.ran);
        for o in [map, pin] {
            assert!(world.get(o).unwrap().locals.ints.get("GOT").is_none(), "{o:x}");
        }
    }

    /// SignalEvent (0x00657E40): a failed pop of the object (0x00657E60), the event (`JZ` at 0x00657E82) or the int
    /// (`JZ` at 0x00657E9D) fails the script (-639), nothing queued.
    #[test]
    fn signal_event_0x00657e40_fails_on_a_failed_pop() {
        let mut world = World::default();
        let c = signal_receiver(&mut world);
        let event = || {
            [
                Op::Const(I(5)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
            ]
        };
        let command = SIGNAL_EVENT;
        let mut cases = Vec::new();
        // The object an int.
        let mut ops = vec![Op::Const(I(0))];
        ops.extend(event());
        ops.extend([Op::Const(I(1)), Op::Action { command, args: 3 }, Op::Retn]);
        cases.push(ops);
        // The event an int.
        cases.push(vec![
            Op::Const(I(0)),
            Op::Const(I(5)),
            Op::Const(O(c)),
            Op::Action { command, args: 3 },
            Op::Retn,
        ]);
        // bProcessImmediate a float.
        let mut ops = vec![Op::Const(F(1.0))];
        ops.extend(event());
        ops.extend([Op::Const(O(c)), Op::Action { command, args: 3 }, Op::Retn]);
        cases.push(ops);
        for ops in cases {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert_eq!(world.waiting(), 0);
        }
    }

    /// SignalEvent (0x00657E40): nothing pushed (`XOR EAX,EAX` at 0x00657EE3 and 0x00657F01): the three arguments consumed,
    /// the cell under them as it was.
    #[test]
    fn signal_event_0x00657e40_pushes_nothing() {
        let mut world = World::default();
        let c = signal_receiver(&mut world);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(F(1.5)),
                Op::Const(I(0)),
                Op::Const(I(5)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::Const(O(c)),
                Op::Action {
                    command: SIGNAL_EVENT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = c;
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        assert_eq!(machine.stack(), [F(1.5)]);
    }

    /// [`signal_scripts`] with "own" too: SetLocalInt(OBJECT_SELF, "OWN", 1), the script a DelayEvent may name.
    fn delay_scripts() -> Table {
        let own = Script::assemble(
            "own",
            vec![
                Op::Const(I(1)),
                s("OWN"),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        );
        let mut scripts = signal_scripts();
        scripts.0.insert("own".to_owned(), Arc::new(own));
        scripts
    }

    /// Runs, as the module, `F(1.5)` pushed first, then `DelayEvent(seconds, receiver, Event(kind), script)` (with `script`
    /// left off the call where it is `None`), then, with `read`, `GetLocalInt(receiver, "GOT")`; the stack it leaves.
    fn run_delay(
        world: &mut World,
        scripts: &mut Table,
        receiver: u32,
        kind: i32,
        seconds: f32,
        script: Option<&str>,
        read: bool,
    ) -> Vec<Value> {
        let mut ops = vec![Op::Const(F(1.5))];
        if let Some(name) = script {
            ops.push(s(name));
        }
        ops.extend([
            Op::Const(I(kind)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Const(O(receiver)),
            Op::Const(F(seconds)),
            Op::Action {
                command: DELAY_EVENT,
                args: if script.is_some() { 4 } else { 3 },
            },
        ]);
        if read {
            ops.extend([
                s("GOT"),
                Op::Const(O(receiver)),
                Op::Action {
                    command: GET_LOCAL_INT,
                    args: 2,
                },
            ]);
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = Functions::new(world);
        f.scripts = Some(scripts);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// DelayEvent (0x00657F30): the script name is popped for 4 or more arguments alone (`CMP argc,4 / JL` at 0x00657FAA),
    /// else it is empty: a call of 3 queues the event for the object's own script and leaves the cell under its arguments.
    #[test]
    fn delay_event_0x00657f30_takes_no_script_for_three_arguments() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(
            run_delay(&mut world, &mut scripts, c, 5, 0.0, None, true),
            [F(1.5), I(0)]
        );
        assert_eq!(world.waiting(), 1);
        dispatch(&mut world, &mut scripts, None);
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.ints.get("GOT"), Some(&5));
        assert!(l.ints.get("OWN").is_none());
    }

    /// DelayEvent (0x00657F30): AddEventDeltaTime (0x0065806F) even at 0 seconds: the event is not delivered inside the
    /// call but at a drain once due, and a delay of 2 seconds is not due before them.
    #[test]
    fn delay_event_0x00657f30_queues_even_at_0_seconds() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(
            run_delay(&mut world, &mut scripts, c, 5, 0.0, Some(""), true),
            [F(1.5), I(0)]
        );
        assert_eq!(world.waiting(), 1);
        dispatch(&mut world, &mut scripts, None);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
        run_delay(&mut world, &mut scripts, c, 6, 2.0, Some(""), false);
        assert!(dispatch(&mut world, &mut scripts, None).ran.is_empty());
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
        world.now += 2.0;
        dispatch(&mut world, &mut scripts, None);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&6));
        assert_eq!(world.waiting(), 0);
    }

    /// DelayEvent (0x00657F30): a non-empty script name is the event's own script (+0x2C, 0x00658023), run at delivery in
    /// place of the object's where engineevents.gda names none; an empty one leaves the object's.
    #[test]
    fn delay_event_0x00657f30_runs_the_named_script_in_place_of_the_objects() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let c = signal_receiver(&mut world);
        run_delay(&mut world, &mut scripts, c, 5, 0.0, Some("own"), false);
        dispatch(&mut world, &mut scripts, None);
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.ints.get("OWN"), Some(&1));
        assert!(l.ints.get("GOT").is_none());
        run_delay(&mut world, &mut scripts, c, 5, 0.0, Some(""), false);
        dispatch(&mut world, &mut scripts, None);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
    }

    /// DelayEvent (0x00657F30): an id GetGameObjectById does not answer (`JZ` at 0x00657FFA), the party among them, queues
    /// nothing and has the event freed (0x00658084).
    #[test]
    fn delay_event_0x00657f30_queues_nothing_for_an_id_not_found_or_the_party() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let party = world.party();
        world.get_mut(party).unwrap().script = "recv".into();
        for o in [0xDEAD, OBJECT_INVALID, party] {
            run_delay(&mut world, &mut scripts, o, 5, 0.0, Some(""), false);
            assert_eq!(world.waiting(), 0, "{o:x}");
        }
        assert!(dispatch(&mut world, &mut scripts, None).ran.is_empty());
    }

    /// DelayEvent (0x00657F30): a failed pop of the seconds, the object, the event or the script name (each to -639 at
    /// 0x00657FDE) fails the script, nothing queued.
    #[test]
    fn delay_event_0x00657f30_fails_on_a_failed_pop() {
        let mut world = World::default();
        let c = signal_receiver(&mut world);
        let command = DELAY_EVENT;
        let event = [
            Op::Const(I(5)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
        ];
        // Each case: the four cells pushed last first (script, event, object, seconds), one of the wrong type.
        let cases: Vec<Vec<Op>> = vec![
            [vec![s("")], event.to_vec(), vec![Op::Const(O(c)), Op::Const(I(1))]].concat(),
            [vec![s("")], event.to_vec(), vec![Op::Const(I(1)), Op::Const(F(0.0))]].concat(),
            vec![s(""), Op::Const(I(5)), Op::Const(O(c)), Op::Const(F(0.0))],
            [
                vec![Op::Const(I(1))],
                event.to_vec(),
                vec![Op::Const(O(c)), Op::Const(F(0.0))],
            ]
            .concat(),
        ];
        for mut ops in cases {
            ops.extend([Op::Action { command, args: 4 }, Op::Retn]);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
            assert_eq!(world.waiting(), 0);
        }
    }

    /// DelayEvent (0x00657F30): nothing pushed (`XOR EAX,EAX` at 0x0065809F): the four arguments consumed, the cell under
    /// them as it was.
    #[test]
    fn delay_event_0x00657f30_pushes_nothing() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(
            run_delay(&mut world, &mut scripts, c, 5, 1.0, Some("own"), false),
            [F(1.5)]
        );
    }

    /// SignalEvent and DelayEvent name the receiver apart from the event: a copied event keeps its target field, and an
    /// event with none is given the receiver at delivery (0x00657E40, 0x006985F0). A trap's ENTER, signalled on to the
    /// trap itself, must still name the creature that stepped in (Glyph of Paralysis paralysed the trap otherwise).
    #[test]
    fn a_signalled_event_keeps_its_target() {
        let mut world = World::default();
        let first = world.add(ObjectType::Creature, "a", "a", world.module(), Vec3::ZERO);
        let second = world.add(ObjectType::Creature, "b", "b", world.module(), Vec3::ZERO);
        let third = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(first).unwrap().script = "first_core".into();
        world.get_mut(second).unwrap().script = "second_core".into();
        // first_core: signal the event it holds on to the second, with DelayEvent 1 s on to the second again.
        let first_core = Script::assemble(
            "first_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Const(Value::Object(second)),
                Op::Action {
                    command: SIGNAL_EVENT,
                    args: 3,
                },
                s(""),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Const(Value::Object(second)),
                Op::Const(Value::Float(1.0)),
                Op::Action {
                    command: DELAY_EVENT,
                    args: 4,
                },
                Op::Retn,
            ],
        );
        // second_core: print whether the event's target is the third creature.
        let second_core = Script::assemble(
            "second_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Object(third)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TARGET,
                    args: 1,
                },
                Op::Equal(crate::scripting::machine::Pair::ObjectObject),
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table(
            [("first_core", first_core), ("second_core", second_core)]
                .into_iter()
                .map(|(n, s)| (n.to_owned(), Arc::new(s)))
                .collect(),
        );
        // An event for the first, whose target field is the third.
        let mut event = EventData::new(1001);
        event.target = third;
        world.queue_to(
            first,
            Queued {
                at: 0.0,
                event,
                script: None,
            },
        );
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        world.now = 1.0;
        let later = dispatch(&mut world, &mut scripts, None);
        assert!(later.ran.iter().all(|r| r.3.is_ok()), "{:?}", later.ran);
        let seen: Vec<_> = done.log.iter().chain(&later.log).collect();
        assert_eq!(seen, ["1", "1"]);
    }

    #[test]
    fn commands_queued_carried_out_and_completed() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 2.0, 0.0));
        world.get_mut(creature).unwrap().script = "creature_core".into();
        // AddCommand(OBJECT_SELF, CommandPlayAnimation(640, 1, 0, 1)); then
        // AddCommand(OBJECT_SELF, CommandWait(2.5)); then print the queue's size.
        let creature_core = Script::assemble(
            "creature_core",
            vec![
                Op::Const(Value::Int(-1)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(640)),
                Op::Action {
                    command: COMMAND_PLAY_ANIMATION,
                    args: 4,
                },
                Op::SelfObject,
                Op::Action {
                    command: ADD_COMMAND,
                    args: 5,
                },
                Op::MovSp(-4),
                Op::Const(Value::Int(-1)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(2.5)),
                Op::Action {
                    command: COMMAND_WAIT,
                    args: 1,
                },
                Op::SelfObject,
                Op::Action {
                    command: ADD_COMMAND,
                    args: 5,
                },
                Op::MovSp(-4),
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: GET_COMMAND_QUEUE_SIZE,
                    args: 1,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                // The event's integer 0 and 1, as COMMAND_COMPLETE carries them.
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table(
            [("creature_core".to_owned(), Arc::new(creature_core))]
                .into_iter()
                .collect(),
        );
        let mut spawn = EventData::new(3);
        spawn.target = creature;
        world.queue(Queued {
            at: 0.0,
            event: spawn,
            script: None,
        });
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(done.log, ["2", "0"]);
        // The host takes the first command: the animation, with its arguments as given.
        let first = world.start_next(creature).unwrap().clone();
        assert_eq!((first.kind, first.ints.as_slice()), (14, &[640, 1, 0, 1][..]));
        world.complete(creature, 1);
        // Its end at the next step's head runs COMMAND_COMPLETE (36) at once: the script ran again and queued two more.
        world.step += 1;
        let done = crate::scripting::events::end_finished_commands(&mut world, Some(&mut scripts), None);
        assert_eq!(done.ran[0].2, 36);
        assert_eq!(done.log, ["3", "14"]);
        let next = world.start_next(creature).unwrap();
        assert_eq!((next.kind, next.floats.as_slice()), (13, &[2.5][..]));
    }

    /// GetAttackTarget (522, 0x00655000): the combat data's +4, written when an attack command begins and put back to none
    /// on leaving combat (SetCombatState 525 to 0); it outlasts the attack's end.
    #[test]
    fn get_attack_target_follows_the_attack_command() {
        use crate::game::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hurlock = world.add(ObjectType::Creature, "h", "", area, Vec3::ZERO);
        let archer = world.add(ObjectType::Creature, "a", "", area, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(call(&mut world, area, 522, &[O(hurlock)]), [O(OBJECT_INVALID)]);
        let attack = |target| crate::game::commands::CommandData {
            kind: crate::game::commands::ATTACK,
            objects: vec![target],
            ..Default::default()
        };
        // A target that is not there is not kept.
        world.add_command(hurlock, attack(OBJECT_INVALID));
        world.start_next(hurlock);
        assert_eq!(call(&mut world, area, 522, &[O(hurlock)]), [O(OBJECT_INVALID)]);
        world.complete(hurlock, 1);
        world.advance_step();
        world.add_command(hurlock, attack(archer));
        world.start_next(hurlock);
        assert_eq!(call(&mut world, area, 522, &[O(hurlock)]), [O(archer)]);
        // The attack's end leaves it.
        world.complete(hurlock, 1);
        world.advance_step();
        assert_eq!(call(&mut world, area, 522, &[O(hurlock)]), [O(archer)]);
        // Leaving combat clears it (SetCombatState returns at once for a state held, so it was in combat).
        call(&mut world, area, 525, &[O(hurlock), I(1)]);
        call(&mut world, area, 525, &[O(hurlock), I(0)]);
        assert_eq!(call(&mut world, area, 522, &[O(hurlock)]), [O(OBJECT_INVALID)]);
    }

    fn st(text: &str) -> Value {
        Value::String(Arc::from(text))
    }

    /// GetLocalInt (0x00655FA0): the object popped first, then the name; the int stored under it (0x00702EA3).
    #[test]
    fn get_local_int_0x00655fa0_answers_the_stored_int() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.set_int("N", 42);
        world.get_mut(c).unwrap().locals.set_int("M", -7);
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("N")]), [I(42)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("M")]), [I(-7)]);
    }

    /// GetLocalInt (0x00655FA0): a name the table does not hold answers 0 (0x00702EAA).
    #[test]
    fn get_local_int_0x00655fa0_answers_0_for_a_missing_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.set_int("N", 42);
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("X")]), [I(0)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("")]), [I(0)]);
    }

    /// GetLocalInt (0x00655FA0): the int table alone (FindVariable 0x00702D50 with type 1); a name held only as another
    /// type answers 0.
    #[test]
    fn get_local_int_0x00655fa0_reads_the_int_table_alone() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.insert("F".to_owned(), 3.0);
        l.strings.insert("S".to_owned(), "5".to_owned());
        l.objects.insert("O".to_owned(), a);
        for name in ["F", "S", "O"] {
            assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st(name)]), [I(0)], "{name}");
        }
    }

    /// GetLocalInt (0x00655FA0): an area (type byte 4, 0x00656056) and the module (3, 0x0065606B) answer from their own
    /// tables, as any placeable or item does from its own.
    #[test]
    fn get_local_int_0x00655fa0_reads_an_areas_and_the_modules_own_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let chest = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let item = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for (o, v) in [(a, 1), (module, 2), (chest, 3), (item, 4)] {
            world.get_mut(o).unwrap().locals.set_int("N", v);
        }
        for (o, v) in [(a, 1), (module, 2), (chest, 3), (item, 4)] {
            assert_eq!(
                call(&mut world, chest, GET_LOCAL_INT, &[O(o), st("N")]),
                [I(v)],
                "{o:x}"
            );
        }
    }

    /// GetLocalInt (0x00655FA0): the party, a world map and a pin have no table (slot 0x18 null, 0x00656085): 0, whatever
    /// is stored under the name.
    #[test]
    fn get_local_int_0x00655fa0_answers_0_for_an_object_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world.get_mut(o).unwrap().locals.set_int("N", 9);
            assert_eq!(
                call(&mut world, module, GET_LOCAL_INT, &[O(o), st("N")]),
                [I(0)],
                "{o:x}"
            );
        }
    }

    /// GetLocalInt (0x00655FA0): an id GetGameObjectById does not find answers 0 (0x00656051).
    #[test]
    fn get_local_int_0x00655fa0_answers_0_for_an_id_not_found() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        for o in [0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                call(&mut world, module, GET_LOCAL_INT, &[O(o), st("N")]),
                [I(0)],
                "{o:x}"
            );
        }
    }

    /// GetLocalInt (0x00655FA0): a failed pop of the object (0x00656006) or of the name (0x00656031) fails the script.
    #[test]
    fn get_local_int_0x00655fa0_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_INT;
        for ops in [
            vec![
                Op::Const(st("N")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        }
    }

    /// GetLocalInt (0x00655FA0): one int pushed over what was there, and a read makes no variable.
    #[test]
    fn get_local_int_0x00655fa0_pushes_one_int_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let ops = vec![
            Op::Const(F(1.5)),
            Op::Const(st("X")),
            Op::Const(O(c)),
            Op::Action {
                command: GET_LOCAL_INT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        assert_eq!(machine.stack(), [F(1.5), I(0)]);
        assert!(world.get(c).unwrap().locals.ints.get("X").is_none());
    }

    /// Runs `ops` with `caller` as OBJECT_SELF and answers the stack it leaves.
    fn run_ops(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    /// The event a handle stands for, `None` for the null handle.
    fn event_of(world: &World, v: &Value) -> Option<EventData> {
        match v {
            Value::Engine(Engine { kind: EVENT, id }) => match world.engine(*id) {
                Some(EngineData::Event(e)) => Some(e.clone()),
                _ => None,
            },
            v => panic!("an event wanted, {v:?} found"),
        }
    }

    /// An event of `kind` holding `n` as its first int.
    fn stored_event(kind: i32, n: i32) -> EventData {
        let mut e = EventData::new(kind);
        e.ints.push(n);
        e
    }

    /// GetLocalEvent (0x006571F0): the object popped first (0x0065723E), then the name (0x00657269); a copy of the event
    /// stored under it (ForScript_GetLocalEvent 0x007030C0, CScriptEvent_copy), from a creature's, an area's (type byte
    /// 4, 0x006572B3) and the module's (3, 0x006572C6) own table.
    #[test]
    fn get_local_event_0x006571f0_answers_the_stored_event() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        for (o, n) in [(c, 1), (a, 2), (module, 3)] {
            world
                .get_mut(o)
                .unwrap()
                .locals
                .events
                .insert("E".to_owned(), stored_event(7, n));
        }
        for (o, n) in [(c, 1), (a, 2), (module, 3)] {
            let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(stack.len(), 1, "{o:x}");
            assert_eq!(event_of(&world, &stack[0]), Some(stored_event(7, n)), "{o:x}");
        }
    }

    /// GetLocalEvent (0x006571F0): the event pushed is a copy; a change to it leaves the one stored as it was.
    #[test]
    fn get_local_event_0x006571f0_pushes_a_copy() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .events
            .insert("E".to_owned(), stored_event(7, 1));
        // SetEventInteger(GetLocalEvent(c, "E"), 0, 99).
        let stack = run_ops(
            &mut world,
            c,
            vec![
                Op::Const(I(99)),
                Op::Const(I(0)),
                Op::Const(st("E")),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_EVENT,
                    args: 2,
                },
                Op::Action {
                    command: crate::scripting::commands::SET_EVENT_INTEGER,
                    args: 3,
                },
                Op::Retn,
            ],
        );
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, [99]);
        assert_eq!(world.get(c).unwrap().locals.events["E"], stored_event(7, 1));
    }

    /// GetLocalEvent (0x006571F0): a name the table does not hold answers a new default event, type 0
    /// (ForScript_GetLocalEvent's CScriptEvent() branch), not the null one: GetEventInteger reads it as 0, not -1.
    #[test]
    fn get_local_event_0x006571f0_answers_a_default_event_for_a_missing_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .events
            .insert("E".to_owned(), stored_event(7, 1));
        let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(c), st("X")]);
        assert_eq!(event_of(&world, &stack[0]), Some(EventData::new(0)));
        // A name held only as an int is not an event.
        world.get_mut(c).unwrap().locals.set_int("N", 5);
        let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(c), st("N")]);
        assert_eq!(event_of(&world, &stack[0]), Some(EventData::new(0)));
        // GetEventInteger(GetLocalEvent(c, "X"), 0).
        let stack = run_ops(
            &mut world,
            c,
            vec![
                Op::Const(I(0)),
                Op::Const(st("X")),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_EVENT,
                    args: 2,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack, [I(0)]);
    }

    /// GetLocalEvent (0x006571F0): the event table alone is searched (FindVariable 0x00702D50 with type 8, `PUSH 0x8` at
    /// 0x007030E5): a name held only as an int, a float, a string or an object answers the default event, type 0 with
    /// creator and target -1 (CScriptEvent() 0x0069BAC0).
    #[test]
    fn get_local_event_0x006571f0_reads_the_event_table_alone() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("I".to_owned(), 3);
        l.floats.insert("F".to_owned(), 1.5);
        l.strings.insert("S".to_owned(), "x".to_owned());
        l.objects.insert("O".to_owned(), a);
        for name in ["I", "F", "S", "O"] {
            let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(c), st(name)]);
            let e = event_of(&world, &stack[0]).expect("not the null event");
            assert_eq!(e, EventData::new(0), "{name}");
            assert_eq!(
                (e.kind, e.creator, e.target),
                (0, OBJECT_INVALID, OBJECT_INVALID),
                "{name}"
            );
        }
    }

    /// GetLocalEvent (0x006571F0): an id GetGameObjectById does not find (`JZ` at 0x006572A1) pushes the null event
    /// (StackPushEngineStructure(0, null) at 0x0065731D), which GetEventInteger answers -1 for.
    #[test]
    fn get_local_event_0x006571f0_pushes_the_null_event_for_an_id_not_found() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        for o in [0xDEAD, OBJECT_INVALID] {
            let stack = call(&mut world, module, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(stack, [Value::Engine(Engine { kind: EVENT, id: 0 })], "{o:x}");
            assert_eq!(event_of(&world, &stack[0]), None, "{o:x}");
        }
        // GetEventInteger(GetLocalEvent(0xDEAD, "E"), 0).
        let stack = run_ops(
            &mut world,
            module,
            vec![
                Op::Const(I(0)),
                Op::Const(st("E")),
                Op::Const(O(0xDEAD)),
                Op::Action {
                    command: GET_LOCAL_EVENT,
                    args: 2,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack, [I(-1)]);
    }

    /// GetLocalEvent (0x006571F0): the party, a world map and a pin have no table (slot 0x18 null, `JZ` at 0x006572D5):
    /// the null event, whatever is stored under the name.
    #[test]
    fn get_local_event_0x006571f0_pushes_the_null_event_for_an_object_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world
                .get_mut(o)
                .unwrap()
                .locals
                .events
                .insert("E".to_owned(), stored_event(7, 1));
            let stack = call(&mut world, module, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(stack, [Value::Engine(Engine { kind: EVENT, id: 0 })], "{o:x}");
        }
    }

    /// GetLocalEvent (0x006571F0): a failed pop of the object (0x00657258) or of the name (0x00657283) fails the script.
    #[test]
    fn get_local_event_0x006571f0_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_EVENT;
        for ops in [
            vec![
                Op::Const(st("E")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        }
    }

    /// GetLocalEvent (0x006571F0): one event pushed over what was there, the two arguments consumed, and a read makes
    /// no variable.
    #[test]
    fn get_local_event_0x006571f0_pushes_one_event_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let stack = run_ops(
            &mut world,
            c,
            vec![
                Op::Const(F(1.5)),
                Op::Const(st("X")),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_EVENT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], F(1.5));
        assert_eq!(event_of(&world, &stack[1]), Some(EventData::new(0)));
        assert!(!world.get(c).unwrap().locals.events.contains_key("X"));
    }

    /// The locals declared first, as a host with the templates' VarTables says.
    struct LocalsDeclared;
    impl crate::world::game::Data for LocalsDeclared {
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

    /// The script `SetLocalEvent(object, name, event)` with `event` kept in the world, run with `data` over a float 1.5
    /// pushed first; the stack it leaves.
    fn set_local_event(
        world: &mut World,
        object: u32,
        name: &str,
        event: EventData,
        data: Option<&dyn crate::world::game::Data>,
    ) -> Vec<Value> {
        let id = world.keep(EngineData::Event(event));
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(F(1.5)),
                Op::Const(Value::Engine(Engine { kind: EVENT, id })),
                Op::Const(st(name)),
                Op::Const(O(object)),
                Op::Action {
                    command: SET_LOCAL_EVENT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = Functions::new(world);
        f.data = data;
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// SetLocalEvent (0x00657380): the object popped first (0x006573CB), then the name (0x006573F6), then the event
    /// (0x00657427); a copy stored in a creature's, a placeable's, an item's, an area's (type byte 4, 0x00657456) and the
    /// module's (3, 0x00657467) table, which GetLocalEvent reads back.
    #[test]
    fn set_local_event_0x00657380_stores_the_event_for_get_local_event() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let i = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for (n, o) in [c, p, i, a, module].into_iter().enumerate() {
            set_local_event(&mut world, o, "E", stored_event(7, n as i32), None);
            assert_eq!(
                world.get(o).unwrap().locals.events["E"],
                stored_event(7, n as i32),
                "{o:x}"
            );
            let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(event_of(&world, &stack[0]), Some(stored_event(7, n as i32)), "{o:x}");
        }
    }

    /// SetLocalEvent (0x00657380): a copy is stored (ForScript_SetLocalEvent 0x00703F80: CScriptEvent_copy, or operator=
    /// over the one held): the event the script holds is left as it was, the stored one apart from it, and a second set
    /// of the name replaces it.
    #[test]
    fn set_local_event_0x00657380_stores_a_copy_and_replaces() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let id = world.keep(EngineData::Event(stored_event(7, 1)));
        // SetLocalEvent(c, "E", e); then SetEventInteger(GetLocalEvent(c, "E"), 0, 99), the copy read back changed alone.
        let handle = Value::Engine(Engine { kind: EVENT, id });
        let ops = vec![
            Op::Const(handle.clone()),
            Op::Const(st("E")),
            Op::Const(O(c)),
            Op::Action {
                command: SET_LOCAL_EVENT,
                args: 3,
            },
            Op::Const(I(99)),
            Op::Const(I(0)),
            Op::Const(st("E")),
            Op::Const(O(c)),
            Op::Action {
                command: GET_LOCAL_EVENT,
                args: 2,
            },
            Op::Action {
                command: crate::scripting::commands::SET_EVENT_INTEGER,
                args: 3,
            },
            Op::Retn,
        ];
        let stack = run_ops(&mut world, c, ops);
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, [99]);
        assert_eq!(world.get(c).unwrap().locals.events["E"], stored_event(7, 1));
        assert_eq!(event_of(&world, &handle), Some(stored_event(7, 1)));
        set_local_event(&mut world, c, "E", stored_event(8, 2), None);
        assert_eq!(world.get(c).unwrap().locals.events["E"], stored_event(8, 2));
        assert_eq!(world.get(c).unwrap().locals.events.len(), 1);
    }

    /// SetLocalEvent (0x00657380): create 0 (`PUSH 0x0` at 0x006574AD): with the locals declared first, a name the event
    /// table does not hold is not made, one held only as an int neither, and a declared one is overwritten.
    #[test]
    fn set_local_event_0x00657380_creates_no_variable() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.events.insert("KNOWN".to_owned(), EventData::new(0));
        l.ints.declare("INT".to_owned(), 1);
        for name in ["NEW", "INT", "KNOWN"] {
            set_local_event(&mut world, c, name, stored_event(7, 1), Some(&LocalsDeclared));
        }
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.events.get("KNOWN"), Some(&stored_event(7, 1)));
        assert!(!l.events.contains_key("NEW"));
        assert!(!l.events.contains_key("INT"));
        assert_eq!(l.ints.get("INT"), Some(&1));
    }

    /// ForScript_SetLocalEvent (0x00703F80): a variable already holding an event takes the given one over it
    /// (CScriptEvent::operator= at 0x00703FF6), its kind and its arrays alike; the name still holds one event.
    #[test]
    fn for_script_set_local_event_0x00703f80_a_held_event_is_replaced() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .events
            .insert("E".to_owned(), stored_event(7, 1));
        set_local_event(&mut world, c, "E", stored_event(8, 2), Some(&LocalsDeclared));
        let events = &world.get(c).unwrap().locals.events;
        assert_eq!(events.get("E"), Some(&stored_event(8, 2)));
        assert_eq!(events.len(), 1);
    }

    /// SetLocalEvent (0x00657380): an id GetGameObjectById does not find (`JZ` at 0x00657444) stores nothing and the
    /// script goes on.
    #[test]
    fn set_local_event_0x00657380_stores_nothing_for_an_id_not_found() {
        let mut world = World::default();
        let module = world.module();
        for o in [0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                set_local_event(&mut world, o, "E", stored_event(7, 1), None),
                [F(1.5)],
                "{o:x}"
            );
        }
        assert!(world.get(module).unwrap().locals.events.is_empty());
    }

    /// SetLocalEvent (0x00657380): the party, a world map and a pin have no table (slot 0x18 null, `JZ` at 0x00657476):
    /// nothing is written, and GetLocalEvent answers them the null event.
    #[test]
    fn set_local_event_0x00657380_writes_nothing_for_an_object_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            set_local_event(&mut world, o, "E", stored_event(7, 1), None);
            assert!(world.get(o).unwrap().locals.events.is_empty(), "{o:x}");
            let stack = call(&mut world, module, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(stack, [Value::Engine(Engine { kind: EVENT, id: 0 })], "{o:x}");
        }
    }

    /// SetLocalEvent (0x00657380): a failed pop of the object (0x006573E5), the name (0x00657410) or the event
    /// (`JZ` at 0x0065742E) fails the script, and nothing is stored.
    #[test]
    fn set_local_event_0x00657380_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let id = world.keep(EngineData::Event(stored_event(7, 1)));
        let event = Op::Const(Value::Engine(Engine { kind: EVENT, id }));
        let command = SET_LOCAL_EVENT;
        for ops in [
            vec![
                event.clone(),
                Op::Const(st("E")),
                Op::Const(I(1)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
            vec![
                event.clone(),
                Op::Const(I(1)),
                Op::Const(O(c)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(st("E")),
                Op::Const(O(c)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        }
        assert!(world.get(c).unwrap().locals.events.is_empty());
    }

    /// SetLocalEvent (0x00657380): the name (0x006573F6) and the event (0x00657427) are popped before the object is
    /// looked up (GetGameObjectById at 0x0065743B): one of the wrong type fails the script for an id that is no object.
    #[test]
    fn set_local_event_0x00657380_pops_before_the_object_is_looked_up() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(stored_event(7, 1)));
        let event = Op::Const(Value::Engine(Engine { kind: EVENT, id }));
        let command = SET_LOCAL_EVENT;
        for ops in [
            vec![
                event,
                Op::Const(I(1)),
                Op::Const(O(OBJECT_INVALID)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(st("E")),
                Op::Const(O(OBJECT_INVALID)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = world.module();
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        }
    }

    /// SetLocalEvent (0x00657380): nothing pushed (`XOR EAX,EAX` at 0x006574DD, no push): the three arguments consumed,
    /// the stack under them as it was.
    #[test]
    fn set_local_event_0x00657380_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert_eq!(set_local_event(&mut world, c, "E", stored_event(7, 1), None), [F(1.5)]);
    }

    /// GetStringLength (0x00657CC0): the popped string's size field ([ESP+0x18], the wide string's length), pushed as an
    /// int: UTF-16 code units, so a character past the BMP counts 2 and one in it 1, whatever its UTF-8 bytes.
    #[test]
    fn get_string_length_0x00657cc0_counts_utf16_units() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        for (s, n) in [("abcd", 4), ("é", 1), ("日本", 2), ("😀", 2), ("a😀b", 4)] {
            assert_eq!(call(&mut world, module, GET_STRING_LENGTH, &[st(s)]), [I(n)], "{s}");
        }
    }

    /// GetStringLength (0x00657CC0): the empty string answers 0.
    #[test]
    fn get_string_length_0x00657cc0_answers_0_for_the_empty_string() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        assert_eq!(call(&mut world, module, GET_STRING_LENGTH, &[st("")]), [I(0)]);
    }

    /// GetStringLength (0x00657CC0): a failed pop (StackPopString 0x00657D0A; -639 at 0x00657D24), a value not a string or
    /// an empty stack, fails the script.
    #[test]
    fn get_string_length_0x00657cc0_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_STRING_LENGTH;
        for ops in [
            vec![Op::Const(I(4)), Op::Action { command, args: 1 }, Op::Retn],
            vec![Op::Const(O(module)), Op::Action { command, args: 1 }, Op::Retn],
            vec![Op::Action { command, args: 1 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        }
    }

    /// GetStringLength (0x00657CC0): one int pushed (StackPushInteger 0x00657D36), the string consumed, the stack under it
    /// as it was.
    #[test]
    fn get_string_length_0x00657cc0_pushes_one_int() {
        let mut world = World::default();
        let module = world.module();
        let stack = run_ops(
            &mut world,
            module,
            vec![
                Op::Const(F(1.5)),
                Op::Const(st("xyz")),
                Op::Action {
                    command: GET_STRING_LENGTH,
                    args: 1,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack, [F(1.5), I(3)]);
    }

    /// GetLocalFloat (0x00656290): the object popped first, then the name; the float stored under it, as stored
    /// (ForScript_GetLocalFloat 0x00702EC0, the variable's +0xC).
    #[test]
    fn get_local_float_0x00656290_answers_the_stored_float() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.insert("F".to_owned(), 2.75);
        l.floats.insert("G".to_owned(), -0.125);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("F")]), [F(2.75)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("G")]), [F(-0.125)]);
    }

    /// GetLocalFloat (0x00656290): a name the float table does not hold answers 0.0 (FLDZ at 0x00702EC5).
    #[test]
    fn get_local_float_0x00656290_answers_0_for_a_missing_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.floats.insert("F".to_owned(), 1.0);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("X")]), [F(0.0)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("")]), [F(0.0)]);
    }

    /// GetLocalFloat (0x00656290): the float table alone (FindVariable with type 2); a name held only as another type
    /// answers 0.0.
    #[test]
    fn get_local_float_0x00656290_reads_the_float_table_alone() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("I".to_owned(), 3);
        l.strings.insert("S".to_owned(), "4.5".to_owned());
        l.objects.insert("O".to_owned(), a);
        for name in ["I", "S", "O"] {
            assert_eq!(
                call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st(name)]),
                [F(0.0)],
                "{name}"
            );
        }
    }

    /// GetLocalFloat (0x00656290): an area (type byte 4, 0x00656346) and the module (3, 0x0065635B) answer from their
    /// own tables.
    #[test]
    fn get_local_float_0x00656290_reads_an_areas_and_the_modules_own_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        world.get_mut(a).unwrap().locals.floats.insert("F".to_owned(), 1.5);
        world.get_mut(module).unwrap().locals.floats.insert("F".to_owned(), 2.5);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(a), st("F")]), [F(1.5)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(module), st("F")]), [F(2.5)]);
    }

    /// GetLocalFloat (0x00656290): the party, a world map and a pin have no table (slot 0x18 null, 0x00656375): 0.0,
    /// whatever is stored under the name.
    #[test]
    fn get_local_float_0x00656290_answers_0_for_an_object_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world.get_mut(o).unwrap().locals.floats.insert("F".to_owned(), 9.5);
            assert_eq!(
                call(&mut world, module, GET_LOCAL_FLOAT, &[O(o), st("F")]),
                [F(0.0)],
                "{o:x}"
            );
        }
    }

    /// GetLocalFloat (0x00656290): an id GetGameObjectById does not find answers 0.0 (0x00656341, the FLDZ at
    /// 0x00656388).
    #[test]
    fn get_local_float_0x00656290_answers_0_for_an_id_not_found() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        for o in [0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                call(&mut world, module, GET_LOCAL_FLOAT, &[O(o), st("F")]),
                [F(0.0)],
                "{o:x}"
            );
        }
    }

    /// GetLocalFloat (0x00656290): a failed pop of the object (0x006562F6) or of the name (0x00656321) fails the script.
    #[test]
    fn get_local_float_0x00656290_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_FLOAT;
        for ops in [
            vec![
                Op::Const(st("F")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        }
    }

    /// GetLocalFloat (0x00656290): one float pushed over what was there, and a read makes no variable.
    #[test]
    fn get_local_float_0x00656290_pushes_one_float_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(st("X")),
            Op::Const(O(c)),
            Op::Action {
                command: GET_LOCAL_FLOAT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        assert_eq!(machine.stack(), [I(7), F(0.0)]);
        assert!(world.get(c).unwrap().locals.floats.get("X").is_none());
    }

    /// GetLocalString (0x00656590): the object popped first (0x006565E8), then the name (0x00656624); a creature's or a
    /// placeable's own table (slot 0x18's +0x2E0, 0x00656684) gives the string stored under it (0x00702EF0's copy).
    #[test]
    fn get_local_string_0x00656590_answers_the_stored_string() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "Alistair".to_owned());
        world
            .get_mut(p)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "chest".to_owned());
        assert_eq!(
            call(&mut world, a, GET_LOCAL_STRING, &[O(c), st("S")]),
            [st("Alistair")]
        );
        assert_eq!(call(&mut world, a, GET_LOCAL_STRING, &[O(p), st("S")]), [st("chest")]);
    }

    /// GetLocalString (0x00656590): an area (type byte 4, slot 8's +0x260 at 0x00656657) and the module (3, slot 0x1C's
    /// +0x394 at 0x0065666A) answer from their own tables.
    #[test]
    fn get_local_string_0x00656590_reads_an_areas_and_the_modules_own_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        world
            .get_mut(a)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "area".to_owned());
        world
            .get_mut(module)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "module".to_owned());
        assert_eq!(call(&mut world, a, GET_LOCAL_STRING, &[O(a), st("S")]), [st("area")]);
        assert_eq!(
            call(&mut world, a, GET_LOCAL_STRING, &[O(module), st("S")]),
            [st("module")]
        );
    }

    /// GetLocalString (0x00656590): a name with no string variable gives the empty string (g_emptyString in 0x00702EF0),
    /// the string table alone being read (FindVariable's type 3): an int, a float or an object of the name is not answered.
    #[test]
    fn get_local_string_0x00656590_answers_empty_for_a_name_not_a_string() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.strings.insert("S".to_owned(), "x".to_owned());
        l.ints.insert("I".to_owned(), 3);
        l.floats.insert("F".to_owned(), 1.5);
        l.objects.insert("O".to_owned(), a);
        for name in ["X", "", "I", "F", "O"] {
            assert_eq!(
                call(&mut world, a, GET_LOCAL_STRING, &[O(c), st(name)]),
                [st("")],
                "{name}"
            );
        }
    }

    /// GetLocalString (0x00656590): an id GetGameObjectById does not find (`JZ` at 0x00656641), or the party, a world map
    /// or a pin, which have no table (slot 0x18 null, 0x00656679), push the string constructed empty at 0x006565D3,
    /// whatever is stored under the name.
    #[test]
    fn get_local_string_0x00656590_answers_empty_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world
                .get_mut(o)
                .unwrap()
                .locals
                .strings
                .insert("S".to_owned(), "kept".to_owned());
        }
        for o in [party, map, pin, 0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                call(&mut world, module, GET_LOCAL_STRING, &[O(o), st("S")]),
                [st("")],
                "{o:x}"
            );
        }
    }

    /// GetLocalString (0x00656590): a failed pop of the object (0x006565E8) or of the name (0x00656624) fails the script
    /// (-639 at 0x0065660F).
    #[test]
    fn get_local_string_0x00656590_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_STRING;
        for ops in [
            vec![
                Op::Const(st("S")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        }
    }

    /// GetLocalString (0x00656590): one string pushed (0x006566E3) in the two arguments' place, over what was there, on a
    /// hit and a miss alike; a read makes no variable.
    #[test]
    fn get_local_string_0x00656590_pushes_one_string_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "v".to_owned());
        for (name, answer) in [("S", "v"), ("X", "")] {
            let ops = vec![
                Op::Const(I(7)),
                Op::Const(st(name)),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_STRING,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            machine.run(&script, &mut Functions::new(&mut world)).unwrap();
            assert_eq!(machine.stack(), [I(7), st(answer)], "{name}");
        }
        assert!(world.get(c).unwrap().locals.strings.get("X").is_none());
    }

    /// GetLocalObject (0x006568D0): the object popped first (0x0065691C), then the name (0x00656947); a creature's,
    /// placeable's or item's own table (slot 0x18's +0x2E0, 0x006569C0) gives the id stored under it (0x00702FC7).
    #[test]
    fn get_local_object_0x006568d0_answers_the_stored_id() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let i = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for (o, v) in [(c, p), (p, i), (i, c)] {
            world.get_mut(o).unwrap().locals.objects.insert("O".to_owned(), v);
        }
        for (o, v) in [(c, p), (p, i), (i, c)] {
            assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(o), st("O")]), [O(v)], "{o:x}");
        }
    }

    /// GetLocalObject (0x006568D0): the stored dword is pushed as it is (0x00702FC7, no lookup before 0x006569FE): a
    /// destroyed object's id, or a number that was never an object's, comes back unchanged.
    #[test]
    fn get_local_object_0x006568d0_gives_the_stored_id_unchecked() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let gone = world.add(ObjectType::Creature, "g", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.objects.insert("GONE".to_owned(), gone);
        l.objects.insert("NONE".to_owned(), 0xDEAD);
        world.destroy(gone);
        assert!(world.get(gone).is_none());
        assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st("GONE")]), [O(gone)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st("NONE")]), [O(0xDEAD)]);
    }

    /// GetLocalObject (0x006568D0): an area (type byte 4, slot 8's +0x260 at 0x00656993) and the module (3, slot 0x1C's
    /// +0x394 at 0x006569A6) answer from their own tables.
    #[test]
    fn get_local_object_0x006568d0_reads_an_areas_and_the_modules_own_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(a).unwrap().locals.objects.insert("O".to_owned(), c);
        world.get_mut(module).unwrap().locals.objects.insert("O".to_owned(), a);
        assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(a), st("O")]), [O(c)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(module), st("O")]), [O(a)]);
    }

    /// GetLocalObject (0x006568D0): a name the object table does not hold, the empty one too, gives OBJECT_INVALID (the
    /// dword at 0x00B5940C, returned at 0x00702FD3), whatever other names the table holds.
    #[test]
    fn get_local_object_0x006568d0_answers_invalid_for_a_missing_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.objects.insert("O".to_owned(), a);
        assert_eq!(
            call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st("X")]),
            [O(OBJECT_INVALID)]
        );
        assert_eq!(
            call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st("")]),
            [O(OBJECT_INVALID)]
        );
    }

    /// GetLocalObject (0x006568D0): a name with no object variable gives OBJECT_INVALID (0x00702FCE), the object table
    /// alone being read (FindVariable's type 4, 0x00702FBB): an int, a float or a string of the name is not answered.
    #[test]
    fn get_local_object_0x006568d0_answers_invalid_for_a_name_not_an_object() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.objects.insert("O".to_owned(), a);
        l.ints.insert("I".to_owned(), 3);
        l.floats.insert("F".to_owned(), 1.5);
        l.strings.insert("S".to_owned(), "x".to_owned());
        for name in ["X", "", "I", "F", "S"] {
            assert_eq!(
                call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st(name)]),
                [O(OBJECT_INVALID)],
                "{name}"
            );
        }
    }

    /// GetLocalObject (0x006568D0): an id GetGameObjectById does not find (`JZ` at 0x00656981), or the party, a world map
    /// or a pin, which have no table (`JZ` at 0x006569B5), push -1 (`OR ESI,0xffffffff` at 0x006569C6), OBJECT_INVALID,
    /// whatever is stored under the name.
    #[test]
    fn get_local_object_0x006568d0_answers_invalid_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world.get_mut(o).unwrap().locals.objects.insert("O".to_owned(), module);
        }
        for o in [party, map, pin, 0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                call(&mut world, module, GET_LOCAL_OBJECT, &[O(o), st("O")]),
                [O(OBJECT_INVALID)],
                "{o:x}"
            );
        }
    }

    /// GetLocalObject (0x006568D0): a failed pop of the object (0x0065691C) or of the name (0x00656947) fails the script
    /// (-639 at 0x00656936 and 0x00656961).
    #[test]
    fn get_local_object_0x006568d0_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_OBJECT;
        for ops in [
            vec![
                Op::Const(st("O")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(machine.run(&script, &mut Functions::new(&mut world)).is_err());
        }
    }

    /// GetLocalObject (0x006568D0): one object pushed (0x006569FE) in the two arguments' place, over what was there, on a
    /// hit and a miss alike; a read makes no variable.
    #[test]
    fn get_local_object_0x006568d0_pushes_one_object_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.objects.insert("O".to_owned(), a);
        for (name, answer) in [("O", a), ("X", OBJECT_INVALID)] {
            let ops = vec![
                Op::Const(I(7)),
                Op::Const(st(name)),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            machine.run(&script, &mut Functions::new(&mut world)).unwrap();
            assert_eq!(machine.stack(), [I(7), O(answer)], "{name}");
        }
        assert!(world.get(c).unwrap().locals.objects.get("X").is_none());
    }

    /// SetLocalInt (0x00656120) run on its own: the int, the name, then the object pushed (the object on top), with
    /// `below` under them; the run's result and the stack it leaves.
    fn set_local_int(
        world: &mut World,
        below: &[Value],
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend([
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let result = machine.run(&script, &mut Functions::new(world));
        (result, machine.stack().to_vec())
    }

    /// SetLocalInt (0x00656120): the object, the name, then the int popped; the int stored under the name, which
    /// GetLocalInt (0x00655FA0) gives back, and a second set overwrites it.
    #[test]
    fn set_local_int_0x00656120_stores_the_int_under_the_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, _) = set_local_int(&mut world, &[], O(c), st("N"), I(42));
        assert!(r.is_ok());
        assert_eq!(world.get(c).unwrap().locals.ints.get("N"), Some(&42));
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("N")]), [I(42)]);
        set_local_int(&mut world, &[], O(c), st("N"), I(-3)).0.unwrap();
        assert_eq!(world.get(c).unwrap().locals.ints.get("N"), Some(&-3));
    }

    /// SetLocalInt (0x00656120): the store's flag 1 (0x00656249) sets the variable's changed byte (+0x10), a declared
    /// variable's too.
    #[test]
    fn set_local_int_0x00656120_marks_the_variable_changed() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.declare("D".to_owned(), 1);
        assert!(!l.is_changed(crate::world::state::script_variables::LocalKind::Int, "D"));
        set_local_int(&mut world, &[], O(c), st("D"), I(2)).0.unwrap();
        set_local_int(&mut world, &[], O(c), st("N"), I(3)).0.unwrap();
        let l = &world.get(c).unwrap().locals;
        assert!(l.is_changed(crate::world::state::script_variables::LocalKind::Int, "D"));
        assert!(l.is_changed(crate::world::state::script_variables::LocalKind::Int, "N"));
    }

    /// SetLocalInt (0x00656120): the int table alone; a name held as a float, string or object keeps it, and the int
    /// is a variable of its own.
    #[test]
    fn set_local_int_0x00656120_writes_the_int_table_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.insert("V".to_owned(), 1.5);
        l.strings.insert("V".to_owned(), "s".to_owned());
        l.objects.insert("V".to_owned(), a);
        set_local_int(&mut world, &[], O(c), st("V"), I(9)).0.unwrap();
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.ints.get("V"), Some(&9));
        assert_eq!(l.floats.get("V"), Some(&1.5));
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
        assert_eq!(l.objects.get("V"), Some(&a));
    }

    /// SetLocalInt (0x00656120): an area (type byte 4, 0x006561E7) and the module (3, 0x006561FC) are written in their
    /// own tables.
    #[test]
    fn set_local_int_0x00656120_writes_an_areas_and_the_modules_own_table() {
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        set_local_int(&mut world, &[], O(a), st("N"), I(1)).0.unwrap();
        set_local_int(&mut world, &[], O(module), st("N"), I(2)).0.unwrap();
        assert_eq!(world.get(a).unwrap().locals.ints.get("N"), Some(&1));
        assert_eq!(world.get(module).unwrap().locals.ints.get("N"), Some(&2));
    }

    /// SetLocalInt (0x00656120): the party, a world map and a pin have no table (slot 0x18 null, `JZ` at 0x00656214):
    /// nothing is written and the script goes on.
    #[test]
    fn set_local_int_0x00656120_writes_nothing_on_an_object_with_no_table() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            let (r, _) = set_local_int(&mut world, &[], O(o), st("N"), I(5));
            assert!(r.is_ok(), "{o:x}");
            assert!(world.get(o).unwrap().locals.ints.get("N").is_none(), "{o:x}");
        }
    }

    /// SetLocalInt (0x00656120): an id GetGameObjectById does not find writes nothing, with no error (0x006561E2).
    #[test]
    fn set_local_int_0x00656120_writes_nothing_for_an_id_not_found() {
        let mut world = World::default();
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_int(&mut world, &[], O(o), st("N"), I(5));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(world.get(0xDEAD).is_none());
    }

    /// SetLocalInt (0x00656120): a failed pop of the object (0x00656185), the name (0x006561B0) or the int (0x006561CC)
    /// fails the script; the int's is popped before the lookup, so an object not found fails the same.
    #[test]
    fn set_local_int_0x00656120_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert!(set_local_int(&mut world, &[], I(1), st("N"), I(5)).0.is_err(), "object");
        assert!(set_local_int(&mut world, &[], O(c), I(1), I(5)).0.is_err(), "name");
        assert!(set_local_int(&mut world, &[], O(c), st("N"), F(5.0)).0.is_err(), "int");
        assert!(
            set_local_int(&mut world, &[], O(0xDEAD), st("N"), F(5.0)).0.is_err(),
            "int, no object"
        );
        assert!(world.get(c).unwrap().locals.ints.get("N").is_none());
    }

    /// SetLocalInt (0x00656120): create 0 (`PUSH 0x0` at 0x0065624B): with the locals declared first, a name the int table
    /// does not hold is not made (`JZ` at 0x00703DC3), and a declared one is overwritten.
    #[test]
    fn set_local_int_0x00656120_creates_no_variable() {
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
        fn set(world: &mut World, object: u32, name: &str, value: i32) {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(value)),
                    Op::Const(st(name)),
                    Op::Const(O(object)),
                    Op::Action {
                        command: SET_LOCAL_INT,
                        args: 3,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = world.module();
            let mut f = Functions::new(world);
            f.data = Some(&Declared);
            machine.run(&script, &mut f).unwrap();
        }
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.declare("KNOWN".to_owned(), 1);
        // Declared as a float alone: the int table does not hold it.
        l.floats.declare("FLOAT".to_owned(), 1.0);
        for name in ["NEW", "FLOAT"] {
            set(&mut world, c, name, 7);
            assert!(world.get(c).unwrap().locals.ints.get(name).is_none(), "{name}");
        }
        set(&mut world, c, "KNOWN", 7);
        assert_eq!(world.get(c).unwrap().locals.ints.get("KNOWN"), Some(&7));
    }

    /// SetLocalInt (0x00656120) pushes nothing: what was under its arguments is left as it was.
    #[test]
    fn set_local_int_0x00656120_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, stack) = set_local_int(&mut world, &[F(1.5)], O(c), st("N"), I(5));
        assert!(r.is_ok());
        assert_eq!(stack, [F(1.5)]);
    }

    /// SetLocalFloat (0x00656420) run on its own: the float, the name, then the object pushed (the object on top), with
    /// `below` under them and `data` as the host's; the run's result and the stack it leaves.
    fn set_local_float(
        world: &mut World,
        data: Option<&dyn crate::world::game::Data>,
        below: &[Value],
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend([
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_FLOAT,
                args: 3,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = Functions::new(world);
        f.data = data;
        let result = machine.run(&script, &mut f);
        (result, machine.stack().to_vec())
    }

    /// SetLocalFloat (0x00656420): the object, the name, then the float popped; the float stored as given, which
    /// GetLocalFloat (0x00656290) gives back, and a second set overwrites it.
    #[test]
    fn set_local_float_0x00656420_stores_the_float_under_the_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        set_local_float(&mut world, None, &[], O(c), st("F"), F(2.75))
            .0
            .unwrap();
        assert_eq!(world.get(c).unwrap().locals.floats.get("F"), Some(&2.75));
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("F")]), [F(2.75)]);
        set_local_float(&mut world, None, &[], O(c), st("F"), F(-0.125))
            .0
            .unwrap();
        assert_eq!(world.get(c).unwrap().locals.floats.get("F"), Some(&-0.125));
    }

    /// SetLocalFloat (0x00656420): the store's flag 1 (0x00656549) sets the variable's changed byte, a declared
    /// variable's too.
    #[test]
    fn set_local_float_0x00656420_marks_the_variable_changed() {
        use crate::world::state::script_variables::LocalKind;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.floats.declare("D".to_owned(), 1.0);
        assert!(!world.get(c).unwrap().locals.is_changed(LocalKind::Float, "D"));
        set_local_float(&mut world, None, &[], O(c), st("D"), F(2.0)).0.unwrap();
        assert!(world.get(c).unwrap().locals.is_changed(LocalKind::Float, "D"));
    }

    /// SetLocalFloat (0x00656420): create 0 (0x0065654B): with the locals declared first, a name the float table does not
    /// hold is not made, and a declared one is overwritten.
    #[test]
    fn set_local_float_0x00656420_creates_no_variable() {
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
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.declare("KNOWN".to_owned(), 1.0);
        // Declared as an int alone: the float table does not hold it.
        l.ints.declare("INT".to_owned(), 1);
        for name in ["NEW", "INT"] {
            set_local_float(&mut world, Some(&Declared), &[], O(c), st(name), F(7.5))
                .0
                .unwrap();
            assert!(world.get(c).unwrap().locals.floats.get(name).is_none(), "{name}");
        }
        set_local_float(&mut world, Some(&Declared), &[], O(c), st("KNOWN"), F(7.5))
            .0
            .unwrap();
        assert_eq!(world.get(c).unwrap().locals.floats.get("KNOWN"), Some(&7.5));
    }

    /// SetLocalFloat (0x00656420): the float table alone (type 2); a name held as an int, string or object keeps it.
    #[test]
    fn set_local_float_0x00656420_writes_the_float_table_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("V".to_owned(), 3);
        l.strings.insert("V".to_owned(), "s".to_owned());
        l.objects.insert("V".to_owned(), a);
        set_local_float(&mut world, None, &[], O(c), st("V"), F(9.5)).0.unwrap();
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.floats.get("V"), Some(&9.5));
        assert_eq!(l.ints.get("V"), Some(&3));
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
        assert_eq!(l.objects.get("V"), Some(&a));
    }

    /// SetLocalFloat (0x00656420): an area (type byte 4, 0x006564E7) and the module (3, 0x006564FC) are written in their
    /// own tables.
    #[test]
    fn set_local_float_0x00656420_writes_an_areas_and_the_modules_own_table() {
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        set_local_float(&mut world, None, &[], O(a), st("F"), F(1.5)).0.unwrap();
        set_local_float(&mut world, None, &[], O(module), st("F"), F(2.5))
            .0
            .unwrap();
        assert_eq!(world.get(a).unwrap().locals.floats.get("F"), Some(&1.5));
        assert_eq!(world.get(module).unwrap().locals.floats.get("F"), Some(&2.5));
    }

    /// SetLocalFloat (0x00656420): the party, a world map and a pin have no table (`JZ` at 0x00656514): nothing is
    /// written and the script goes on.
    #[test]
    fn set_local_float_0x00656420_writes_nothing_on_an_object_with_no_table() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            let (r, _) = set_local_float(&mut world, None, &[], O(o), st("F"), F(5.0));
            assert!(r.is_ok(), "{o:x}");
            assert!(world.get(o).unwrap().locals.floats.get("F").is_none(), "{o:x}");
        }
    }

    /// SetLocalFloat (0x00656420): an id GetGameObjectById does not find writes nothing, with no error (0x006564E2).
    #[test]
    fn set_local_float_0x00656420_writes_nothing_for_an_id_not_found() {
        let mut world = World::default();
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_float(&mut world, None, &[], O(o), st("F"), F(5.0));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(world.get(0xDEAD).is_none());
    }

    /// SetLocalFloat (0x00656420): a failed pop of the object (0x00656485), the name (0x006564B0) or the float
    /// (0x006564CC) fails the script; the float's comes before the lookup, so an object not found fails the same.
    #[test]
    fn set_local_float_0x00656420_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert!(
            set_local_float(&mut world, None, &[], I(1), st("F"), F(5.0)).0.is_err(),
            "object"
        );
        assert!(
            set_local_float(&mut world, None, &[], O(c), I(1), F(5.0)).0.is_err(),
            "name"
        );
        assert!(
            set_local_float(&mut world, None, &[], O(c), st("F"), I(5)).0.is_err(),
            "float"
        );
        assert!(
            set_local_float(&mut world, None, &[], O(0xDEAD), st("F"), I(5))
                .0
                .is_err(),
            "float, no object"
        );
        assert!(world.get(c).unwrap().locals.floats.get("F").is_none());
        assert!(world.get(c).unwrap().locals.ints.get("F").is_none());
    }

    /// SetLocalFloat (0x00656420) pushes nothing: what was under its arguments is left as it was.
    #[test]
    fn set_local_float_0x00656420_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, stack) = set_local_float(&mut world, None, &[I(4)], O(c), st("F"), F(5.0));
        assert!(r.is_ok());
        assert_eq!(stack, [I(4)]);
    }

    /// SetLocalString (0x00656750) run on its own: the string, the name, then the object pushed (the object on top), with
    /// `below` under them and `data` as the host's; the run's result and the stack it leaves.
    fn set_local_string_run(
        world: &mut World,
        data: Option<&dyn crate::world::game::Data>,
        below: &[Value],
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend([
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_STRING,
                args: 3,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = Functions::new(world);
        f.data = data;
        let result = machine.run(&script, &mut f);
        (result, machine.stack().to_vec())
    }

    /// SetLocalString (0x00656750): the object, the name, then the string popped; a creature's or a placeable's table
    /// (slot 0x18's +0x2E0, 0x00656852) takes the string as given, which GetLocalString (0x00656590) gives back, and a
    /// second set overwrites it.
    #[test]
    fn set_local_string_0x00656750_stores_the_string_under_the_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        for o in [c, p] {
            set_local_string_run(&mut world, None, &[], O(o), st("S"), st(" Hello, Warden "))
                .0
                .unwrap();
            assert_eq!(
                call(&mut world, a, GET_LOCAL_STRING, &[O(o), st("S")]),
                [st(" Hello, Warden ")],
                "{o:x}"
            );
            set_local_string_run(&mut world, None, &[], O(o), st("S"), st(""))
                .0
                .unwrap();
            assert_eq!(
                world.get(o).unwrap().locals.strings.get("S").map(String::as_str),
                Some(""),
                "{o:x}"
            );
        }
    }

    /// SetLocalString (0x00656750): the store's flag 1 (`PUSH 0x1` at 0x00656878) sets the variable's changed byte
    /// (+0x10, 0x00703E5C), a declared variable's too.
    #[test]
    fn set_local_string_0x00656750_marks_the_variable_changed() {
        use crate::world::state::script_variables::LocalKind;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .strings
            .declare("D".to_owned(), String::new());
        assert!(!world.get(c).unwrap().locals.is_changed(LocalKind::Text, "D"));
        set_local_string_run(&mut world, None, &[], O(c), st("D"), st("x"))
            .0
            .unwrap();
        assert!(world.get(c).unwrap().locals.is_changed(LocalKind::Text, "D"));
    }

    /// SetLocalString (0x00656750): create 0 (`PUSH EBX` at 0x0065687A): with the locals declared first, a name the string
    /// table does not hold is not made (`JZ` at 0x00703E46), and a declared one is overwritten.
    #[test]
    fn set_local_string_0x00656750_creates_no_variable() {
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
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.strings.declare("KNOWN".to_owned(), String::new());
        // Declared as a float alone: the string table does not hold it.
        l.floats.declare("FLOAT".to_owned(), 1.0);
        for name in ["NEW", "FLOAT"] {
            set_local_string_run(&mut world, Some(&Declared), &[], O(c), st(name), st("v"))
                .0
                .unwrap();
            assert!(world.get(c).unwrap().locals.strings.get(name).is_none(), "{name}");
        }
        set_local_string_run(&mut world, Some(&Declared), &[], O(c), st("KNOWN"), st("v"))
            .0
            .unwrap();
        assert_eq!(
            world.get(c).unwrap().locals.strings.get("KNOWN").map(String::as_str),
            Some("v")
        );
    }

    /// SetLocalString (0x00656750): the string table alone (type 3, 0x00703E3A); a name held as an int, float or object
    /// keeps it.
    #[test]
    fn set_local_string_0x00656750_writes_the_string_table_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("V".to_owned(), 3);
        l.floats.insert("V".to_owned(), 1.5);
        l.objects.insert("V".to_owned(), a);
        set_local_string_run(&mut world, None, &[], O(c), st("V"), st("s"))
            .0
            .unwrap();
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
        assert_eq!(l.ints.get("V"), Some(&3));
        assert_eq!(l.floats.get("V"), Some(&1.5));
        assert_eq!(l.objects.get("V"), Some(&a));
    }

    /// SetLocalString (0x00656750): an area (type byte 4, slot 8's +0x260 at 0x00656827) and the module (3, slot 0x1C's
    /// +0x394 at 0x00656838) are written in their own tables.
    #[test]
    fn set_local_string_0x00656750_writes_an_areas_and_the_modules_own_table() {
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        set_local_string_run(&mut world, None, &[], O(a), st("S"), st("area"))
            .0
            .unwrap();
        set_local_string_run(&mut world, None, &[], O(module), st("S"), st("module"))
            .0
            .unwrap();
        assert_eq!(
            world.get(a).unwrap().locals.strings.get("S").map(String::as_str),
            Some("area")
        );
        assert_eq!(
            world.get(module).unwrap().locals.strings.get("S").map(String::as_str),
            Some("module")
        );
    }

    /// SetLocalString (0x00656750): an id GetGameObjectById does not find (`JZ` at 0x00656815), or the party, a world map
    /// or a pin, which have no table (`JZ` at 0x00656847): nothing is written and the script goes on.
    #[test]
    fn set_local_string_0x00656750_writes_nothing_with_no_table() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            let (r, _) = set_local_string_run(&mut world, None, &[], O(o), st("S"), st("v"));
            assert!(r.is_ok(), "{o:x}");
            assert!(world.get(o).unwrap().locals.strings.get("S").is_none(), "{o:x}");
        }
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_string_run(&mut world, None, &[], O(o), st("S"), st("v"));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(world.get(0xDEAD).is_none());
    }

    /// SetLocalString (0x00656750): a failed pop of the object (0x006567A8), the name (0x006567E4) or the string
    /// (0x006567F8) fails the script (-639 at 0x006567CF); the string's comes before the lookup, so an object not found
    /// fails the same.
    #[test]
    fn set_local_string_0x00656750_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert!(
            set_local_string_run(&mut world, None, &[], I(1), st("S"), st("v"))
                .0
                .is_err(),
            "object"
        );
        assert!(
            set_local_string_run(&mut world, None, &[], O(c), I(1), st("v"))
                .0
                .is_err(),
            "name"
        );
        assert!(
            set_local_string_run(&mut world, None, &[], O(c), st("S"), I(5))
                .0
                .is_err(),
            "string"
        );
        assert!(
            set_local_string_run(&mut world, None, &[], O(0xDEAD), st("S"), F(5.0))
                .0
                .is_err(),
            "string, no object"
        );
        let l = &world.get(c).unwrap().locals;
        assert!(l.strings.get("S").is_none());
        assert!(l.ints.get("S").is_none());
    }

    /// SetLocalString (0x00656750) pushes nothing (EAX 0 at 0x006568AA): what was under its arguments is left as it was.
    #[test]
    fn set_local_string_0x00656750_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, stack) = set_local_string_run(&mut world, None, &[I(4)], O(c), st("S"), st("v"));
        assert!(r.is_ok());
        assert_eq!(stack, [I(4)]);
    }

    /// SetLocalObject (0x00656A50) run on its own: the value, the name, then the object pushed (the object on top), with
    /// `below` under them and `data` as the host's; the run's result and the stack it leaves.
    fn set_local_object_run(
        world: &mut World,
        data: Option<&dyn crate::world::game::Data>,
        below: &[Value],
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend([
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = Functions::new(world);
        f.data = data;
        let result = machine.run(&script, &mut f);
        (result, machine.stack().to_vec())
    }

    /// SetLocalObject (0x00656A50): the object, the name, then the value popped; a creature's, placeable's or item's table
    /// (slot 0x18's +0x2E0, 0x00656B4F) takes the id, which GetLocalObject (0x006568D0) gives back, and a second set
    /// overwrites it.
    #[test]
    fn set_local_object_0x00656a50_stores_the_id_under_the_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let i = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for o in [c, p, i] {
            set_local_object_run(&mut world, None, &[], O(o), st("O"), O(a))
                .0
                .unwrap();
            assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(o), st("O")]), [O(a)], "{o:x}");
            set_local_object_run(&mut world, None, &[], O(o), st("O"), O(c))
                .0
                .unwrap();
            assert_eq!(world.get(o).unwrap().locals.objects.get("O"), Some(&c), "{o:x}");
        }
    }

    /// SetLocalObject (0x00656A50): the value is stored as popped (`MOV EDX,[ESP+0x8]` at 0x00656B75), never looked up:
    /// OBJECT_INVALID, a destroyed object's id and a number that was never an object's are kept as they are.
    #[test]
    fn set_local_object_0x00656a50_stores_the_id_unchecked() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let gone = world.add(ObjectType::Creature, "g", "", a, Vec3::ZERO);
        world.destroy(gone);
        for (name, v) in [("INVALID", OBJECT_INVALID), ("GONE", gone), ("NONE", 0xDEAD)] {
            set_local_object_run(&mut world, None, &[], O(c), st(name), O(v))
                .0
                .unwrap();
            assert_eq!(world.get(c).unwrap().locals.objects.get(name), Some(&v), "{name}");
        }
    }

    /// SetLocalObject (0x00656A50): the store's flag 1 (`PUSH 0x1` at 0x00656B79) sets the variable's changed byte, a
    /// declared variable's too.
    #[test]
    fn set_local_object_0x00656a50_marks_the_variable_changed() {
        use crate::world::state::script_variables::LocalKind;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .objects
            .declare("D".to_owned(), OBJECT_INVALID);
        assert!(!world.get(c).unwrap().locals.is_changed(LocalKind::Object, "D"));
        set_local_object_run(&mut world, None, &[], O(c), st("D"), O(a))
            .0
            .unwrap();
        assert!(world.get(c).unwrap().locals.is_changed(LocalKind::Object, "D"));
    }

    /// SetLocalObject (0x00656A50): an area (type byte 4, slot 8's +0x260 at 0x00656B24) and the module (3, slot 0x1C's
    /// +0x394 at 0x00656B35) are written in their own tables.
    #[test]
    fn set_local_object_0x00656a50_writes_an_areas_and_the_modules_own_table() {
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        set_local_object_run(&mut world, None, &[], O(a), st("O"), O(module))
            .0
            .unwrap();
        set_local_object_run(&mut world, None, &[], O(module), st("O"), O(a))
            .0
            .unwrap();
        assert_eq!(world.get(a).unwrap().locals.objects.get("O"), Some(&module));
        assert_eq!(world.get(module).unwrap().locals.objects.get("O"), Some(&a));
    }

    /// SetLocalObject (0x00656A50): the object table alone (ForScript_SetLocalObject 0x00703E70); a name held as an int,
    /// float or string keeps it.
    #[test]
    fn set_local_object_0x00656a50_writes_the_object_table_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("V".to_owned(), 3);
        l.floats.insert("V".to_owned(), 1.5);
        l.strings.insert("V".to_owned(), "s".to_owned());
        set_local_object_run(&mut world, None, &[], O(c), st("V"), O(a))
            .0
            .unwrap();
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.objects.get("V"), Some(&a));
        assert_eq!(l.ints.get("V"), Some(&3));
        assert_eq!(l.floats.get("V"), Some(&1.5));
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
    }

    /// SetLocalObject (0x00656A50): create 0 (`PUSH 0x0` at 0x00656B7B): with the locals declared first, a name the object
    /// table does not hold is not made, and a declared one is overwritten.
    #[test]
    fn set_local_object_0x00656a50_creates_no_variable() {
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
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.objects.declare("KNOWN".to_owned(), OBJECT_INVALID);
        // Declared as a string alone: the object table does not hold it.
        l.strings.declare("STRING".to_owned(), String::new());
        for name in ["NEW", "STRING"] {
            set_local_object_run(&mut world, Some(&Declared), &[], O(c), st(name), O(a))
                .0
                .unwrap();
            assert!(world.get(c).unwrap().locals.objects.get(name).is_none(), "{name}");
        }
        set_local_object_run(&mut world, Some(&Declared), &[], O(c), st("KNOWN"), O(a))
            .0
            .unwrap();
        assert_eq!(world.get(c).unwrap().locals.objects.get("KNOWN"), Some(&a));
    }

    /// SetLocalObject (0x00656A50): an id GetGameObjectById does not find (`JZ` at 0x00656B12), or the party, a world map
    /// or a pin, which have no table (`JZ` at 0x00656B44): nothing is written and the script goes on.
    #[test]
    fn set_local_object_0x00656a50_writes_nothing_with_no_table() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            let (r, _) = set_local_object_run(&mut world, None, &[], O(o), st("O"), O(module));
            assert!(r.is_ok(), "{o:x}");
            assert!(world.get(o).unwrap().locals.objects.get("O").is_none(), "{o:x}");
        }
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_object_run(&mut world, None, &[], O(o), st("O"), O(module));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(world.get(0xDEAD).is_none());
    }

    /// SetLocalObject (0x00656A50): a failed pop of the object (0x00656A9B), the name (0x00656AC6) or the value
    /// (0x00656AF5) fails the script (-639 at 0x00656AB5 and 0x00656AE0); the value's comes before the lookup, so an
    /// object not found fails the same.
    #[test]
    fn set_local_object_0x00656a50_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert!(
            set_local_object_run(&mut world, None, &[], I(1), st("O"), O(a))
                .0
                .is_err(),
            "object"
        );
        assert!(
            set_local_object_run(&mut world, None, &[], O(c), I(1), O(a)).0.is_err(),
            "name"
        );
        assert!(
            set_local_object_run(&mut world, None, &[], O(c), st("O"), I(5))
                .0
                .is_err(),
            "value"
        );
        assert!(
            set_local_object_run(&mut world, None, &[], O(0xDEAD), st("O"), st("x"))
                .0
                .is_err(),
            "value, no object"
        );
        let l = &world.get(c).unwrap().locals;
        assert!(l.objects.get("O").is_none());
        assert!(l.ints.get("O").is_none());
    }

    /// SetLocalObject (0x00656A50) pushes nothing (EAX 0 at 0x00656B9B): what was under its arguments is left as it was.
    #[test]
    fn set_local_object_0x00656a50_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, stack) = set_local_object_run(&mut world, None, &[I(4)], O(c), st("O"), O(a));
        assert!(r.is_ok());
        assert_eq!(stack, [I(4)]);
    }

    /// GetArea (223, 0x00655000): the object's own area dword (+0x254, 0x00655048), whoever asks and whatever its kind;
    /// a creature's too, the creature cast (0x00655055) mattering to command 0x20A alone.
    #[test]
    fn get_area_0x00655000_answers_the_objects_own_area() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let b = world.add(ObjectType::Area, "b", "b", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let chest = world.add(ObjectType::Placeable, "p", "", b, Vec3::ZERO);
        let item = world.add(ObjectType::Item, "i", "", b, Vec3::ZERO);
        assert_eq!(call(&mut world, c, GET_AREA, &[O(c)]), [O(a)]);
        assert_eq!(call(&mut world, c, GET_AREA, &[O(chest)]), [O(b)]);
        assert_eq!(
            call(&mut world, c, GET_AREA, &[O(item)]),
            [O(b)],
            "not the caller's area"
        );
    }

    /// GetArea (223, 0x00655000): an id `GetObjectById` does not find answers the -1 ESI starts with (0x0065500C).
    #[test]
    fn get_area_0x00655000_answers_none_for_an_id_not_found() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let module = world.module();
        let party = world.party();
        for o in [a, module, party, 0xDEAD, OBJECT_INVALID] {
            assert_eq!(call(&mut world, a, GET_AREA, &[O(o)]), [O(OBJECT_INVALID)], "{o:x}");
        }
    }

    /// GetAttackTarget (522, 0x00655000): a creature's combat target (`[[creature+0xC60]+4]`, 0x00655063), none when it has
    /// none.
    #[test]
    fn get_attack_target_0x00655000_answers_a_creatures_target() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let foe = world.add(ObjectType::Creature, "f", "", a, Vec3::ZERO);
        assert_eq!(call(&mut world, a, GET_ATTACK_TARGET, &[O(c)]), [O(OBJECT_INVALID)]);
        world.get_mut(c).unwrap().creature.attack_target = Some(foe);
        assert_eq!(call(&mut world, a, GET_ATTACK_TARGET, &[O(c)]), [O(foe)]);
        // The target is read as it is kept: the area's id is not asked of it (0x0065506D).
        assert_eq!(call(&mut world, foe, GET_ATTACK_TARGET, &[O(c)]), [O(foe)]);
    }

    /// GetAttackTarget (522, 0x00655000): anything not a creature answers the -1 default, the slot +0x10 cast answering
    /// null (0x00655059), whatever data the object carries; so does an id not found.
    #[test]
    fn get_attack_target_0x00655000_answers_none_for_a_non_creature() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let foe = world.add(ObjectType::Creature, "f", "", a, Vec3::ZERO);
        let chest = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let item = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for o in [chest, item, a] {
            world.get_mut(o).unwrap().creature.attack_target = Some(foe);
            assert_eq!(
                call(&mut world, a, GET_ATTACK_TARGET, &[O(o)]),
                [O(OBJECT_INVALID)],
                "{o:x}"
            );
        }
        assert_eq!(
            call(&mut world, a, GET_ATTACK_TARGET, &[O(0xDEAD)]),
            [O(OBJECT_INVALID)]
        );
        assert_eq!(
            call(&mut world, a, GET_ATTACK_TARGET, &[O(OBJECT_INVALID)]),
            [O(OBJECT_INVALID)]
        );
    }

    /// Both commands of 0x00655000 push exactly one object over what was on the stack before.
    #[test]
    fn get_area_or_attack_target_0x00655000_pushes_one_object() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        for command in [GET_AREA, GET_ATTACK_TARGET] {
            let ops = vec![
                Op::Const(I(7)),
                Op::Const(O(c)),
                Op::Action { command, args: 1 },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            machine.run(&script, &mut Functions::new(&mut world)).unwrap();
            assert_eq!(machine.stack().len(), 2, "{command}");
            assert_eq!(machine.stack()[0], I(7), "{command}");
            assert!(matches!(machine.stack()[1], O(_)), "{command}");
        }
    }

    /// A pop that finds no object fails the command (-0x27F, 0x0065501D): the script aborts.
    #[test]
    fn get_area_or_attack_target_0x00655000_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        for command in [GET_AREA, GET_ATTACK_TARGET] {
            for ops in [
                vec![Op::Const(I(1)), Op::Action { command, args: 1 }, Op::Retn],
                vec![Op::Action { command, args: 1 }, Op::Retn],
            ] {
                let script = Arc::new(Script::assemble("test", ops));
                let mut machine = Machine::default();
                machine.caller = a;
                assert!(
                    machine.run(&script, &mut Functions::new(&mut world)).is_err(),
                    "{command}"
                );
            }
        }
    }

    /// The other writers of the attack target (DAOLib's note, read in the exe): the ability step (0x00744204), the
    /// validation (0x007C3490), the ability's end (0x00746D32), and the party's attack order (0x00712C05).
    #[test]
    fn the_attack_target_has_its_other_writers() {
        use crate::game::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mage = world.add(ObjectType::Creature, "m", "", area, Vec3::ZERO);
        let foe = world.add(ObjectType::Creature, "f", "", area, Vec3::new(1.0, 0.0, 0.0));
        let ally = world.add(ObjectType::Creature, "y", "", area, Vec3::new(2.0, 0.0, 0.0));
        for c in [mage, foe, ally] {
            world.set_dead_for_test(c, false);
        }
        // The hero in the area: the mage's update runs (an AI level), where the validation and the party byte are made.
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        crate::ai::ai_level::update_all_ai_levels(&mut world);
        let target = |w: &mut World| call(w, area, 522, &[O(mage)]);
        // A cast replaces the target; a self-cast keeps it; a ground-target cast (no object) puts none.
        world.ability_target_written(mage, foe);
        assert_eq!(target(&mut world), [O(foe)]);
        world.ability_target_written(mage, mage);
        assert_eq!(target(&mut world), [O(foe)]);
        world.ability_target_written(mage, ally);
        assert_eq!(target(&mut world), [O(ally)]);
        world.ability_target_written(mage, OBJECT_INVALID);
        assert_eq!(target(&mut world), [O(OBJECT_INVALID)]);
        // A target gone or dead is cleared at the next update, not before.
        world.ability_target_written(mage, foe);
        world.validate_attack_targets();
        assert_eq!(target(&mut world), [O(foe)]);
        world.set_dead_for_test(foe, true);
        world.validate_attack_targets();
        assert_eq!(target(&mut world), [O(OBJECT_INVALID)]);
        // The cast's end clears it for a party member out of combat, not in combat, not for a creature outside the party.
        world.ability_target_written(mage, ally);
        world.ability_target_ended(mage);
        assert_eq!(target(&mut world), [O(ally)], "not in the party");
        world.get_mut(mage).unwrap().state.insert("follower_state", 1);
        // The party byte (+0xC95) the end reads is the update's: made at the mage's next update.
        crate::game::creature_update::raise_update_events(&mut world, 0.0);
        call(&mut world, area, 525, &[O(mage), I(1)]);
        world.ability_target_ended(mage);
        assert_eq!(target(&mut world), [O(ally)], "in combat");
        call(&mut world, area, 525, &[O(mage), I(0)]);
        world.ability_target_written(mage, ally);
        world.ability_target_ended(mage);
        assert_eq!(target(&mut world), [O(OBJECT_INVALID)]);
        // The party's attack order's write is gui/explore_actions.rs's test.
    }

    /// sf-creatures (#18): a tag both areas use finds the one in the hero's area first, the
    /// other after it.
    /// GetObjectByTag (211) as lib-agent-2 read it: a case-sensitive tag, the newest registration
    /// first, SetTag registering again.
    #[test]
    fn get_object_by_tag_case_and_order() {
        use crate::game::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let first = world.add(ObjectType::Creature, "pre100cr_duncan", "", area, Vec3::ZERO);
        let second = world.add(ObjectType::Placeable, "pre100cr_duncan", "", area, Vec3::ZERO);
        let by_tag = |w: &mut World, tag: &str, nth: i32| call(w, area, 211, &[Value::String(tag.into()), I(nth)]);
        assert_eq!(by_tag(&mut world, "PRE100CR_DUNCAN", 0), [O(OBJECT_INVALID)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 0), [O(second)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 1), [O(first)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 2), [O(OBJECT_INVALID)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", -1), [O(OBJECT_INVALID)]);
        // SetTag to the same tag puts it first again.
        call(
            &mut world,
            area,
            210,
            &[O(first), Value::String("pre100cr_duncan".into())],
        );
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 0), [O(first)]);
        assert_eq!(by_tag(&mut world, "pre100cr_duncan", 1), [O(second)]);
    }

    /// GetObjectByTag (211) called from the world's area "a" (`area_world`): the call's answer.
    fn get_object_by_tag(world: &mut World, tag: &str, nth: i32) -> Vec<Value> {
        let area = world.by_tag("a", 0).expect("the area");
        crate::game::combat::tests::call(
            world,
            area,
            GET_OBJECT_BY_TAG,
            &[Value::String(tag.into()), Value::Int(nth)],
        )
    }

    fn area_world() -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        (world, area)
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450: nNth is added to the tag's first entry (0x005FF4BC), so it counts
    /// within the tag's run, newest registration first.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_nth_counts_within_the_tags_run_newest_first() {
        let (mut world, area) = area_world();
        let old = world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "aaa", "", area, Vec3::ZERO);
        let mid = world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "zzz", "", area, Vec3::ZERO);
        let new = world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        assert_eq!(get_object_by_tag(&mut world, "urn", 0), [Value::Object(new)]);
        assert_eq!(get_object_by_tag(&mut world, "urn", 1), [Value::Object(mid)]);
        assert_eq!(get_object_by_tag(&mut world, "urn", 2), [Value::Object(old)]);
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450: an nNth past the tag's run lands on another tag's entry (the ==
    /// test, 0x005FF51D) or past the index's end (0x005FF4DC): OBJECT_INVALID either way.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_an_nth_past_the_run_finds_nothing() {
        let (mut world, area) = area_world();
        world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "urn_b", "", area, Vec3::ZERO);
        assert_eq!(get_object_by_tag(&mut world, "urn", 1), [Value::Object(OBJECT_INVALID)]);
        assert_eq!(
            get_object_by_tag(&mut world, "urn_b", 1),
            [Value::Object(OBJECT_INVALID)]
        );
        assert_eq!(
            get_object_by_tag(&mut world, "urn", 1000),
            [Value::Object(OBJECT_INVALID)]
        );
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450: a negative nNth's unsigned sum lands before the run, on a tag that
    /// sorts lower, or wraps past the count: OBJECT_INVALID.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_a_negative_nth_finds_nothing() {
        let (mut world, area) = area_world();
        world.add(ObjectType::Placeable, "aaa", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        for nth in [-1, -2, i32::MIN] {
            assert_eq!(
                get_object_by_tag(&mut world, "urn", nth),
                [Value::Object(OBJECT_INVALID)],
                "{nth}"
            );
        }
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450 cuts the asked tag to its first 0x40 units (`ECString::Left`,
    /// 0x005FF480), as the index holds tags: a longer tag finds the object sharing those units.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_the_tag_is_cut_to_64_units() {
        let (mut world, area) = area_world();
        let stem = "t".repeat(crate::world::module::TAG_INDEX_UNITS);
        let o = world.add(ObjectType::Placeable, &stem, "", area, Vec3::ZERO);
        assert_eq!(
            get_object_by_tag(&mut world, &format!("{stem}_longer"), 0),
            [Value::Object(o)]
        );
        assert_eq!(
            get_object_by_tag(&mut world, &stem[1..], 0),
            [Value::Object(OBJECT_INVALID)]
        );
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450: a tag no object has answers -1 (`OR EAX, -1` at 0x005FF553),
    /// OBJECT_INVALID.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_a_tag_nothing_has_finds_nothing() {
        let (mut world, area) = area_world();
        assert_eq!(
            get_object_by_tag(&mut world, "nobody", 0),
            [Value::Object(OBJECT_INVALID)]
        );
        world.add(ObjectType::Placeable, "somebody", "", area, Vec3::ZERO);
        assert_eq!(
            get_object_by_tag(&mut world, "nobody", 0),
            [Value::Object(OBJECT_INVALID)]
        );
    }

    /// `CCModule::ForScript_GetObjectByTag` 0x005FF450 compares the entry with `std::operator==` (0x005FF516): exact, case
    /// and all.
    #[test]
    fn for_script_get_object_by_tag_0x005ff450_the_tag_is_matched_case_sensitively() {
        let (mut world, area) = area_world();
        let o = world.add(ObjectType::Placeable, "Lamp", "", area, Vec3::ZERO);
        assert_eq!(get_object_by_tag(&mut world, "Lamp", 0), [Value::Object(o)]);
        assert_eq!(
            get_object_by_tag(&mut world, "lamp", 0),
            [Value::Object(OBJECT_INVALID)]
        );
        assert_eq!(
            get_object_by_tag(&mut world, "LAMP", 0),
            [Value::Object(OBJECT_INVALID)]
        );
    }

    /// GetObjectByTag 0x006597E0 pops the tag first (StackPopString 0x00659831), then nNth (StackPopInteger 0x00659859); a
    /// value of the wrong type at either fails the script (-639, 0x00659847).
    #[test]
    fn get_object_by_tag_0x006597e0_pops_the_tag_then_nth_each_typed() {
        let (mut world, area) = area_world();
        let o = world.add(ObjectType::Placeable, "urn", "", area, Vec3::ZERO);
        let run = |world: &mut World, first: Value, second: Value| {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(second),
                    Op::Const(first),
                    Op::Action {
                        command: GET_OBJECT_BY_TAG,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = area;
            machine
                .run(&script, &mut Functions::new(world))
                .map(|_| machine.stack().to_vec())
        };
        let tag = || Value::String("urn".into());
        assert_eq!(run(&mut world, tag(), Value::Int(0)).unwrap(), [Value::Object(o)]);
        assert!(run(&mut world, Value::Int(0), tag()).is_err());
        assert!(run(&mut world, tag(), Value::Float(0.0)).is_err());
        assert!(run(&mut world, Value::Object(o), Value::Int(0)).is_err());
    }

    /// GetObjectByTag's scope: the current area list's areas and their objects, the party pool
    /// wherever it is with what it holds, and the module; another list's objects not.
    #[test]
    fn get_object_by_tag_scope() {
        let mut world = World::default();
        world.set_area_lists([
            ("pre100ar_kings_camp".to_owned(), "pre01al_kings_camp".to_owned()),
            (
                "pre100ar_kings_camp_night".to_owned(),
                "pre04al_kings_camp_night".to_owned(),
            ),
            (
                "charge_betrayal_ostagar".to_owned(),
                "pre04al_kings_camp_night".to_owned(),
            ),
        ]);
        let module = world.module();
        let day = world.add(
            ObjectType::Area,
            "pre100ar_kings_camp",
            "pre100ar_kings_camp",
            module,
            Vec3::ZERO,
        );
        let night = world.add(
            ObjectType::Area,
            "pre100ar_kings_camp_night",
            "pre100ar_kings_camp_night",
            module,
            Vec3::ZERO,
        );
        let charge = world.add(
            ObjectType::Area,
            "charge_betrayal_ostagar",
            "charge_betrayal_ostagar",
            module,
            Vec3::ZERO,
        );
        let by_day = world.add(ObjectType::Creature, "pre100cr_duncan", "", day, Vec3::ZERO);
        let by_night = world.add(ObjectType::Creature, "pre100cr_duncan", "", night, Vec3::ZERO);
        let elsewhere = world.add(ObjectType::Placeable, "pre_charge", "", charge, Vec3::ZERO);
        // A follower of the pool, in the day camp, and what it holds.
        let alistair = world.add(ObjectType::Creature, "gen00fl_alistair", "", day, Vec3::ZERO);
        world.get_mut(alistair).unwrap().state.insert("follower_state", 2);
        let sword = world.add(ObjectType::Item, "gen_im_sword", "", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(sword).unwrap().item = Some(crate::game::items::ItemData {
            owner: alistair,
            ..crate::game::items::ItemData::of(&Default::default())
        });
        world.get_mut(module).unwrap().tag = "sp_module".into();
        // No list known yet: everything, the newest first.
        assert_eq!(world.tagged("pre100cr_duncan"), [by_night, by_day]);
        world.enter(day);
        assert_eq!(world.current_list.as_deref(), Some("pre01al_kings_camp"));
        assert_eq!(world.tagged("pre100cr_duncan"), [by_day]);
        assert_eq!(world.by_tag("pre100ar_kings_camp_night", 0), None);
        assert_eq!(world.by_tag("pre_charge", 0), None);
        world.enter(night);
        assert_eq!(world.tagged("pre100cr_duncan"), [by_night]);
        // Another area of the list, not the one entered; the area itself by its tag.
        assert_eq!(world.by_tag("pre_charge", 0), Some(elsewhere));
        assert_eq!(world.by_tag("charge_betrayal_ostagar", 0), Some(charge));
        assert_eq!(world.by_tag("pre100ar_kings_camp", 0), None);
        // The pool's member left in the day camp, and its item, are found from the night's list.
        assert_eq!(world.by_tag("gen00fl_alistair", 0), Some(alistair));
        assert_eq!(world.by_tag("gen_im_sword", 0), Some(sword));
        assert_eq!(world.by_tag("player", 0), Some(world.hero()));
        assert_eq!(world.by_tag("sp_module", 0), Some(module));
        // Out of the pool, it stays with its area.
        world.get_mut(alistair).unwrap().state.remove("follower_state");
        assert_eq!(world.by_tag("gen00fl_alistair", 0), None);
        assert_eq!(world.by_tag("gen_im_sword", 0), None);
    }

    #[test]
    fn a_script_named_with_its_extension() {
        assert_eq!(script_stem("preev_item_acquired.nss"), "preev_item_acquired");
        assert_eq!(script_stem("aoe_test.NCS"), "aoe_test");
        assert_eq!(script_stem("creature_core"), "creature_core");
    }

    /// A CommandMoveToLocation made by the script function (559), with bDeactivateAtEnd or not.
    fn move_to(world: &mut World, deactivate: bool) -> crate::game::commands::CommandData {
        use crate::game::commands::Location;
        let at = world.keep(EngineData::Location(Location::default()));
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(deactivate.into())),
                Op::Const(Value::Int(1)),
                Op::Const(Value::Engine(Engine {
                    kind: crate::game::commands::LOCATION,
                    id: at,
                })),
                Op::Action {
                    command: COMMAND_MOVE_TO_LOCATION,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world)).unwrap();
        let Some(Value::Engine(Engine { id, .. })) = machine.stack().last().cloned() else {
            panic!("no command made");
        };
        match world.engine(id) {
            Some(EngineData::Command(c)) => c.clone(),
            _ => panic!("no command kept"),
        }
    }

    /// GetObjectActive (141) of an object.
    fn active(world: &mut World, o: u32) -> bool {
        crate::game::combat::tests::call(world, o, 141, &[Value::Object(o)]) == [Value::Int(1)]
    }

    /// CommandMoveToLocation's bDeactivateAtEnd as lib-agent-2 read it (0x0066F080, 0x00745630,
    /// 0x00746D60): the mover answers inactive from the move's start, and the move's end, by
    /// arrival, failure or a clear, deactivates it and drops its queue; a move without the flag
    /// leaves it be.
    #[test]
    fn a_move_that_deactivates_at_its_end() {
        use crate::game::commands::{CLEARED, FLAG_DEACTIVATE, FLAG_RUN, SUCCESSFUL};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let plain = move_to(&mut world, false);
        let leaving = move_to(&mut world, true);
        assert!(leaving.flag(FLAG_DEACTIVATE) && leaving.flag(FLAG_RUN) && !plain.flag(FLAG_DEACTIVATE));
        // Without the flag: nothing happens at its end.
        let walker = world.add(ObjectType::Creature, "walker", "", area, Vec3::ZERO);
        world.add_command(walker, plain.clone());
        world.start_next(walker);
        assert!(active(&mut world, walker));
        world.complete(walker, SUCCESSFUL);
        world.advance_step();
        assert!(world.get(walker).unwrap().active);
        // Arrival, a failure (-4, no path) and a clear each deactivate.
        for end in [SUCCESSFUL, -4, CLEARED] {
            let c = world.add(ObjectType::Creature, "gossip", "", area, Vec3::ZERO);
            world.add_command(c, leaving.clone());
            world.add_command(c, plain.clone());
            world.start_next(c);
            // Inactive to the scripts while it walks, though still in the world.
            assert!(!active(&mut world, c), "{end}");
            assert!(world.get(c).unwrap().active);
            if end == CLEARED {
                crate::game::combat::tests::call(&mut world, c, 540, &[Value::Object(c)]);
            } else {
                world.complete(c, end);
                world.advance_step();
            }
            let o = world.get(c).unwrap();
            assert!(!o.active && !o.deactivating, "{end}");
            assert!(o.commands.is_empty() && o.current.is_none(), "{end}");
            assert_eq!(
                o.previous.as_ref().map(|p| p.kind),
                Some(crate::game::commands::MOVE_TO_LOCATION)
            );
        }
    }

    /// A member of the active party is not deactivated by its move's end, only its mark cleared
    /// (CCCreature's SetActive 0x006B5D90); a placeable's move completes at once with success, the
    /// flag never read (0x00745630).
    #[test]
    fn a_move_that_deactivates_spares_the_party_and_other_objects() {
        use crate::game::commands::SUCCESSFUL;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let leaving = move_to(&mut world, true);
        let member = world.add(ObjectType::Creature, "gen00fl_alistair", "", area, Vec3::ZERO);
        world.get_mut(member).unwrap().state.insert("follower_state", 1);
        world.add_command(member, leaving.clone());
        world.start_next(member);
        assert!(!active(&mut world, member));
        world.complete(member, SUCCESSFUL);
        world.advance_step();
        assert!(active(&mut world, member));
        let chest = world.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
        world.add_command(chest, leaving);
        assert!(world.start_next(chest).is_none());
        world.advance_step();
        let o = world.get(chest).unwrap();
        assert!(o.active && !o.deactivating);
        assert_eq!(
            o.previous.as_ref().map(|p| p.kind),
            Some(crate::game::commands::MOVE_TO_LOCATION)
        );
        let completions: Vec<Vec<i32>> = std::iter::from_fn(|| world.next_due())
            .filter(|q| q.event.kind == crate::game::commands::COMMAND_COMPLETE && q.event.target == chest)
            .map(|q| q.event.ints)
            .collect();
        assert_eq!(
            completions,
            [vec![crate::game::commands::MOVE_TO_LOCATION, SUCCESSFUL, 0]]
        );
    }

    /// The commands a deactivated mover's COMPLETE handler gives it are dropped after it runs (the
    /// exe runs the handler before the deactivation, whose clear drops them); those another script
    /// gives it are kept.
    #[test]
    fn commands_from_the_complete_handler_of_a_deactivated_mover_are_dropped() {
        use crate::game::commands::SUCCESSFUL;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let leaving = move_to(&mut world, true);
        let gossip = world.add(ObjectType::Creature, "gossip", "", area, Vec3::ZERO);
        world.get_mut(gossip).unwrap().script = "wait_more".into();
        // wait_more: AddCommand(OBJECT_SELF, CommandWait(1.0), FALSE, FALSE, 0).
        let wait_more = Script::assemble(
            "wait_more",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(1.0)),
                Op::Action {
                    command: COMMAND_WAIT,
                    args: 1,
                },
                Op::SelfObject,
                Op::Action {
                    command: ADD_COMMAND,
                    args: 5,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("wait_more".to_owned(), Arc::new(wait_more))].into_iter().collect());
        world.add_command(gossip, leaving.clone());
        world.start_next(gossip);
        world.complete(gossip, SUCCESSFUL);
        world.step += 1;
        crate::scripting::events::end_finished_commands(&mut world, Some(&mut scripts), None);
        assert!(world.idle(gossip));
        // Once only: its next COMPLETE's handler keeps what it queues (made active again, as only an active object steps:
        // StepCommands' head tests its byte +0x2C5).
        world.get_mut(gossip).unwrap().active = true;
        let plain = move_to(&mut world, false);
        world.add_command(gossip, plain);
        world.start_next(gossip);
        world.complete(gossip, SUCCESSFUL);
        world.step += 1;
        crate::scripting::events::end_finished_commands(&mut world, Some(&mut scripts), None);
        assert_eq!(world.get(gossip).unwrap().commands.len(), 1);
    }

    #[test]
    fn a_script_executed_on_an_object() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        // bark: print OBJECT_SELF's tag and object.
        let bark = Script::assemble(
            "bark",
            vec![
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: GET_TAG,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("bark".to_owned(), Arc::new(bark))].into_iter().collect());
        // Deprecated_ExecuteScript(R"bark", dog); then go on.
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Object(dog)),
                s("bark"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("after"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        Machine::default().run(&script, &mut functions).unwrap();
        let expected = ["dog".to_owned(), format!("{dog:x}"), "after".to_owned()];
        assert_eq!(functions.log, expected);
        // With no scripts to run it from, an error.
        let error = Machine::default()
            .run(&script, &mut Functions::new(&mut world))
            .unwrap_err();
        assert!(error.what.contains("no scripts"), "{error}");
    }

    /// Each script run goes on with the world's random numbers: two runs, as two events would
    /// be, do not draw the same (each once drew the first number of one fixed seed).
    #[test]
    fn random_numbers_go_on_from_run_to_run() {
        let mut world = World::default();
        let first = Functions::new(&mut world).random_unit();
        let second = Functions::new(&mut world).random_unit();
        assert_ne!(first, second);
    }

    /// A script printing its event's type and creator.
    fn printer(name: &str) -> Script {
        Script::assemble(
            name,
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                s(name),
                Op::Add(crate::scripting::machine::Pair::StringString),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_CREATOR,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        )
    }

    fn table(names: &[&str]) -> Table {
        Table(names.iter().map(|&n| (n.to_owned(), Arc::new(printer(n)))).collect())
    }

    /// `HandleEvent(Event(1001), R"<name>")` (121), then a print of "after": the script run with
    /// OBJECT_SELF `caller`, and what it printed.
    fn handle_then_print(world: &mut World, scripts: &mut Table, caller: u32, name: &str) -> Vec<String> {
        let script = Script::assemble(
            "denar_core",
            vec![
                Op::Const(Value::Resource(Arc::from(name))),
                Op::Const(Value::Int(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::Action {
                    command: HANDLE_EVENT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("after"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut functions = Functions::new(world);
        functions.scripts = Some(scripts);
        machine.run(&Arc::new(script), &mut functions).unwrap();
        functions.log
    }

    /// #232: Denerim's area script hands its events to `zz_denar_core`, which no source has. The
    /// exe's HandleEvent (0x006586D0) runs nothing then, the area's 0x0067BFB0 not reading
    /// RunScript's result, and returns 0, so the area's script goes on.
    #[test]
    fn handle_event_with_a_missing_script_goes_on() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "den200ar", "den200ar", world.module(), Vec3::ZERO);
        world.get_mut(area).unwrap().script = "denar_core".into();
        let mut scripts = table(&[]);
        let log = handle_then_print(&mut world, &mut scripts, area, "zz_denar_core.ncs");
        assert_eq!(
            log,
            [
                format!("no script zz_denar_core for event 1001 of {area}"),
                "after".to_owned()
            ]
        );
    }

    /// A script handed an event by HandleEvent (0x006586D0) or HandleEvent_String (0x006588E0) that fails (here a
    /// division by zero) does not stop the script that handed it on: neither handler reads an answer from the run
    /// (`RunScript`'s EAX dropped at 0x0067BFDF for an area and at 0x006986A0 for an object; the handlers answer 0 at
    /// 0x006588BF and 0x00658A77), so the caller's next instruction runs, and an object's listeners are told after the
    /// failed script as after any other (0x006986B8).
    #[test]
    fn handle_event_goes_on_after_the_handed_script_fails() {
        let mut world = World::default();
        let creature = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", world.module(), Vec3::ZERO);
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.listen(creature, listener, 1001);
        let mut scripts = table(&["l_core"]);
        let failing = Script::assemble(
            "failing",
            vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(0)),
                Op::Div(crate::scripting::machine::Pair::IntInt),
                Op::Retn,
            ],
        );
        scripts.0.insert("failing".to_owned(), Arc::new(failing));
        let heard = format!("{}l_core", crate::scripting::events::LISTENER);
        for (command, name) in [(HANDLE_EVENT, r("failing")), (HANDLE_EVENT_STRING, s("failing"))] {
            for caller in [creature, area] {
                let script = Script::assemble(
                    "caller",
                    vec![
                        name.clone(),
                        Op::Const(Value::Int(1001)),
                        Op::Action {
                            command: EVENT_COMMAND,
                            args: 1,
                        },
                        Op::Action { command, args: 2 },
                        Op::Const(Value::Int(0)),
                        s("after"),
                        Op::Action {
                            command: PRINT_STRING,
                            args: 2,
                        },
                        Op::Retn,
                    ],
                );
                let mut machine = Machine::default();
                machine.caller = caller;
                let mut functions = Functions::new(&mut world);
                functions.scripts = Some(&mut scripts);
                let result = machine.run(&Arc::new(script), &mut functions);
                let log = functions.log;
                assert!(
                    result.is_ok(),
                    "command {command} on {caller}: the caller is not stopped: {result:?}"
                );
                assert_eq!(
                    log.last().map(String::as_str),
                    Some("after"),
                    "command {command} on {caller}"
                );
                assert!(
                    log.iter().any(|l| l.contains("division by zero")),
                    "the failure is logged: {log:?}"
                );
                assert_eq!(
                    log.contains(&heard),
                    caller == creature,
                    "the creature's listener is told after the failed script: {log:?}"
                );
            }
        }
    }

    /// An event the engine runs at once on the module (`CCModule::EventHandler` 0x005FF850, `RunEventScripts`
    /// 0x005FEB00) or on an area (`CCArea::EventHandler` 0x0067F180, `RunAreaEventScript` 0x0067D6D0) runs the
    /// receiver's own script though the type is switched off on it, leaves the event's target as it was made, and tells
    /// no listener.
    #[test]
    fn an_event_run_at_once_on_an_area_or_the_module_runs_its_own_script_alone() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", module, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        let mut scripts = table(&["own_core", "l_core"]);
        for receiver in [area, module] {
            world.get_mut(receiver).unwrap().script = "own_core".into();
            world.get_mut(receiver).unwrap().disabled_events.insert(1001);
            world.listen(receiver, listener, 1001);
            let mut functions = Functions::new(&mut world);
            functions.scripts = Some(&mut scripts);
            functions.run_on_object(receiver, EventData::new(1001)).unwrap();
            // The printer's two lines: the type and the script, then the event's creator, none.
            assert_eq!(
                functions.log,
                ["1001own_core".to_owned(), format!("{OBJECT_INVALID:x}")]
            );
        }
    }

    /// For a creature the event goes through 0x006985F0, which ignores RunScript's result too and
    /// tells the creature's listeners after it; an area's (0x0067BFB0) tells none. An empty name
    /// takes OBJECT_SELF's own script.
    #[test]
    fn handle_event_delivers_by_the_kind_of_object() {
        let mut world = World::default();
        let creature = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", world.module(), Vec3::ZERO);
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "c_core".into();
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.get_mut(area).unwrap().script = "a_core".into();
        world.listen(creature, listener, 1001);
        world.listen(area, listener, 1001);
        let mut scripts = table(&["c_core", "l_core", "a_core"]);
        let heard = format!("{}l_core", crate::scripting::events::LISTENER);
        let log = handle_then_print(&mut world, &mut scripts, creature, "zz_missing");
        assert_eq!(
            log,
            [
                format!("no script zz_missing for event 1001 of {creature}"),
                heard.clone(),
                format!("{creature:x}"),
                "after".to_owned()
            ]
        );
        let log = handle_then_print(&mut world, &mut scripts, creature, "");
        assert_eq!(
            log,
            [
                "1001c_core".to_owned(),
                format!("{creature:x}"),
                heard,
                format!("{creature:x}"),
                "after".to_owned()
            ]
        );
        let log = handle_then_print(&mut world, &mut scripts, area, "");
        assert_eq!(log, ["1001a_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// #46: HandleEvent_String (133) cuts nothing from its name: the loader asks for "<name>.ncs", so "a_core.ncs" is
    /// "a_core.ncs.ncs", which no source has, and nothing runs, with no error; "a_core" runs. HandleEvent (121) cuts
    /// at the first '.' and runs it.
    #[test]
    fn handle_event_string_keeps_an_extension_and_misses() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        let run = |world: &mut World, scripts: &mut Table, name: &str| {
            let script = Script::assemble(
                "caller",
                vec![
                    s(name),
                    Op::Const(Value::Int(1001)),
                    Op::Action {
                        command: EVENT_COMMAND,
                        args: 1,
                    },
                    Op::Action {
                        command: HANDLE_EVENT_STRING,
                        args: 2,
                    },
                    Op::Retn,
                ],
            );
            let mut machine = Machine::default();
            machine.caller = area;
            let mut functions = Functions::new(world);
            functions.scripts = Some(scripts);
            machine.run(&Arc::new(script), &mut functions).unwrap();
            functions.log
        };
        assert_eq!(
            run(&mut world, &mut scripts, "a_core.ncs"),
            [format!("no script a_core.ncs for event 1001 of {area}")]
        );
        assert_eq!(
            run(&mut world, &mut scripts, "a_core"),
            ["1001a_core".to_owned(), format!("{area:x}")]
        );
        let log = handle_then_print(&mut world, &mut scripts, area, "a_core.ncs");
        assert_eq!(log, ["1001a_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// `CCModule::RunEventScript` (0x005FE840) makes the event it is handed the module's current event (+0x390, 0x005FE84F)
    /// while the script runs: GetCurrentEvent in it reads that event's type and creator.
    #[test]
    fn module_run_event_script_makes_the_event_current() {
        let mut world = World::default();
        let module = world.module();
        let mut scripts = table(&["m_core"]);
        let log = handle_then_print(&mut world, &mut scripts, module, "m_core");
        assert_eq!(
            log,
            ["1001m_core".to_owned(), format!("{module:x}"), "after".to_owned()]
        );
    }

    /// 0x005FE849 keeps the module's current event and 0x005FE886 puts it back after the script: none stays none, and an
    /// outer event is the current one again.
    #[test]
    fn module_run_event_script_puts_back_the_current_event() {
        let mut world = World::default();
        let module = world.module();
        let mut scripts = table(&["m_core"]);
        handle_then_print(&mut world, &mut scripts, module, "m_core");
        assert!(world.get(module).unwrap().current_event.is_none());
        world.get_mut(module).unwrap().current_event = Some(EventData::new(7));
        handle_then_print(&mut world, &mut scripts, module, "m_core");
        let kind = world.get(module).unwrap().current_event.as_ref().map(|e| e.kind);
        assert_eq!(kind, Some(7));
    }

    /// CCArea::RunEventScript (0x0067BFB0): the area's +0x3C4 is the event handed in while its script runs (0x0067BFBF),
    /// OBJECT_SELF the area (its id read at 0x0067BFCE for RunScript at 0x0067BFDF): GetCurrentEvent in the script reads
    /// that event's type and creator.
    #[test]
    fn ccarea_run_event_script_0x0067bfb0_runs_the_script_with_the_event_current() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        let log = handle_then_print(&mut world, &mut scripts, area, "a_core");
        assert_eq!(log, ["1001a_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// CCArea::RunEventScript (0x0067BFB0): the area's current event is kept (EBX at 0x0067BFB9) and put back after the
    /// script (0x0067BFF8): none stays none, and an outer event is the current one again.
    #[test]
    fn ccarea_run_event_script_0x0067bfb0_puts_back_the_current_event() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        handle_then_print(&mut world, &mut scripts, area, "a_core");
        assert!(world.get(area).unwrap().current_event.is_none());
        world.get_mut(area).unwrap().current_event = Some(EventData::new(7));
        let log = handle_then_print(&mut world, &mut scripts, area, "a_core");
        assert_eq!(log[0], "1001a_core");
        let kind = world.get(area).unwrap().current_event.as_ref().map(|e| e.kind);
        assert_eq!(kind, Some(7));
    }

    /// CCArea::RunEventScript (0x0067BFB0) asks no gate and walks no listeners (nothing between 0x0067BFB0 and 0x0067C000
    /// does): a type the area switched off still runs its script, and an object listening to the area hears nothing.
    #[test]
    fn ccarea_run_event_script_0x0067bfb0_has_no_gate_and_tells_no_listener() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.listen(area, listener, 1001);
        world.set_event_enabled(area, 1001, false);
        let mut scripts = table(&["a_core", "l_core"]);
        let log = handle_then_print(&mut world, &mut scripts, area, "a_core");
        assert_eq!(log, ["1001a_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// CCArea::RunEventScript (0x0067BFB0) drops RunScript's answer (EAX unread after 0x0067BFDF): a script the install
    /// lacks runs nothing, and the calling script goes on to its next line.
    #[test]
    fn ccarea_run_event_script_0x0067bfb0_goes_on_past_a_missing_script() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        let log = handle_then_print(&mut world, &mut scripts, area, "zz_none");
        assert_eq!(
            log,
            [
                format!("no script zz_none for event 1001 of {area}"),
                "after".to_owned()
            ]
        );
        assert!(world.get(area).unwrap().current_event.is_none());
    }

    /// HANDLEEVENT (0x006586D0) cuts the resource at its FIRST '.' (`find` from 0 at 0x0065878A, `Left` at 0x00658799):
    /// "a_core.x.ncs" runs a_core, at once, before the caller's next line.
    #[test]
    fn handle_event_cuts_the_name_at_its_first_dot() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        let log = handle_then_print(&mut world, &mut scripts, area, "a_core.x.ncs");
        assert_eq!(log, ["1001a_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// A name empty AFTER the cut (the size tests at 0x006587EA, 0x00658828, 0x00658860 follow the `Left`) takes
    /// OBJECT_SELF's own script: ".ncs" runs the creature's, the area's and the module's.
    #[test]
    fn handle_event_empty_after_the_cut_runs_the_own_script() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "c_core".into();
        world.get_mut(area).unwrap().script = "a_core".into();
        world.get_mut(module).unwrap().script = "m_core".into();
        let mut scripts = table(&["c_core", "a_core", "m_core"]);
        for (object, own) in [(creature, "c_core"), (area, "a_core"), (module, "m_core")] {
            let log = handle_then_print(&mut world, &mut scripts, object, ".ncs");
            assert_eq!(log, [format!("1001{own}"), format!("{object:x}"), "after".to_owned()]);
        }
    }

    /// The party (which GetGameObjectById does not answer, `JZ` at 0x006587CE), a world map and a pin (no slot 0x18 and
    /// neither type byte 4 nor 3, `JNZ` at 0x00658855) run nothing, their own script or the one named: the event is
    /// freed and the caller goes on.
    #[test]
    fn handle_event_on_the_party_a_map_or_a_pin_runs_nothing() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let party = world.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "m", OBJECT_INVALID, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        let mut scripts = table(&["x_core", "own_core"]);
        for object in [party, map, pin] {
            world.get_mut(object).unwrap().script = "own_core".into();
            assert_eq!(handle_then_print(&mut world, &mut scripts, object, "x_core"), ["after"]);
            assert_eq!(handle_then_print(&mut world, &mut scripts, object, ""), ["after"]);
        }
    }

    /// An object that is not there (GetGameObjectById null, `JZ` at 0x006587CE) runs nothing, and HandleEvent succeeds.
    #[test]
    fn handle_event_for_no_object_runs_nothing() {
        let mut world = World::default();
        let mut scripts = table(&["x_core"]);
        assert_eq!(handle_then_print(&mut world, &mut scripts, 0x7777, "x_core"), ["after"]);
    }

    /// A creature's event goes through DeliverEventScript (0x006985F0, called at 0x0065880E), whose gate (IsEventEnabled
    /// at 0x00698633, `JNZ` at 0x0069863C) frees an event of a type the creature switched off: no script and no listener
    /// told. An area's goes to 0x0067BFB0 (at 0x0065884C), which asks no gate: its script runs.
    #[test]
    fn handle_event_is_gated_for_an_object_alone() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.listen(creature, listener, 1001);
        world.set_event_enabled(creature, 1001, false);
        world.set_event_enabled(area, 1001, false);
        let mut scripts = table(&["x_core", "l_core"]);
        assert_eq!(
            handle_then_print(&mut world, &mut scripts, creature, "x_core"),
            ["after"]
        );
        let log = handle_then_print(&mut world, &mut scripts, area, "x_core");
        assert_eq!(log, ["1001x_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// A creature's event goes through DeliverEventScript (0x006985F0, called at 0x0065880E), which fills a target of -1
    /// with the receiver before the script runs: GetEventTarget in it answers the creature. An area's (0x0067BFB0) sets
    /// none.
    #[test]
    fn handle_event_delivery_fills_the_target_for_an_object_alone() {
        let target_printer = |name: &str| {
            Script::assemble(
                name,
                vec![
                    Op::Const(Value::Int(0)),
                    Op::Action {
                        command: GET_CURRENT_EVENT,
                        args: 0,
                    },
                    Op::Action {
                        command: GET_EVENT_TARGET,
                        args: 1,
                    },
                    Op::Action {
                        command: PRINT_OBJECT,
                        args: 2,
                    },
                    Op::Retn,
                ],
            )
        };
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut scripts = Table(
            [("t_core".to_owned(), Arc::new(target_printer("t_core")))]
                .into_iter()
                .collect(),
        );
        let log = handle_then_print(&mut world, &mut scripts, creature, "t_core");
        assert_eq!(log, [format!("{creature:x}"), "after".to_owned()]);
        let log = handle_then_print(&mut world, &mut scripts, area, "t_core");
        assert_eq!(log, [format!("{OBJECT_INVALID:x}"), "after".to_owned()]);
    }

    /// A first value that is not an event (0x00658721), or a second that is a string, not a resource (StackPopResource
    /// at 0x0065874C), fails the script, -639 (0x0065873B, 0x00658766): nothing runs.
    #[test]
    fn handle_event_fails_on_wrong_arguments() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let event = Op::Action {
            command: EVENT_COMMAND,
            args: 1,
        };
        let cases = [
            vec![
                Op::Const(Value::Resource(Arc::from("a_core"))),
                Op::Const(Value::Int(1001)),
            ],
            vec![s("a_core"), Op::Const(Value::Int(1001)), event],
        ];
        for mut ops in cases {
            ops.push(Op::Action {
                command: HANDLE_EVENT,
                args: 2,
            });
            ops.push(Op::Retn);
            let mut scripts = table(&["a_core"]);
            let mut machine = Machine::default();
            machine.caller = area;
            let mut functions = Functions::new(&mut world);
            functions.scripts = Some(&mut scripts);
            assert!(
                machine
                    .run(&Arc::new(Script::assemble("caller", ops)), &mut functions)
                    .is_err()
            );
            assert!(functions.log.is_empty(), "nothing ran: {:?}", functions.log);
        }
    }

    /// `HandleEvent_String(Event(1001), "<name>")` (133), then a print of "after": the script run with OBJECT_SELF
    /// `caller`, and what it printed.
    fn handle_string_then_print(world: &mut World, scripts: &mut Table, caller: u32, name: &str) -> Vec<String> {
        let script = Script::assemble(
            "caller",
            vec![
                s(name),
                Op::Const(Value::Int(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::Action {
                    command: HANDLE_EVENT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("after"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut functions = Functions::new(world);
        functions.scripts = Some(scripts);
        machine.run(&Arc::new(script), &mut functions).unwrap();
        functions.log
    }

    /// HANDLEEVENT_STRING (0x006588E0): an empty string (the size tests at 0x006589AF, 0x006589ED, 0x00658A25) runs
    /// OBJECT_SELF's own script, the creature's, the area's and the module's, before the caller's next line.
    #[test]
    fn handle_event_string_empty_runs_the_own_script() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "c_core".into();
        world.get_mut(area).unwrap().script = "a_core".into();
        world.get_mut(module).unwrap().script = "m_core".into();
        let mut scripts = table(&["c_core", "a_core", "m_core"]);
        for (object, own) in [(creature, "c_core"), (area, "a_core"), (module, "m_core")] {
            let log = handle_string_then_print(&mut world, &mut scripts, object, "");
            assert_eq!(log, [format!("1001{own}"), format!("{object:x}"), "after".to_owned()]);
        }
    }

    /// An area's event goes to CCArea::RunEventScript (0x0067BFB0 at 0x00658A11): its script runs with the event current,
    /// and its listeners are not told; a creature's through DeliverEventScript (0x006985F0 at 0x006589D3), which tells
    /// its listeners after the script.
    #[test]
    fn handle_event_string_tells_listeners_for_an_object_alone() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.listen(creature, listener, 1001);
        world.listen(area, listener, 1001);
        let mut scripts = table(&["x_core", "l_core"]);
        let heard = format!("{}l_core", crate::scripting::events::LISTENER);
        let log = handle_string_then_print(&mut world, &mut scripts, area, "x_core");
        assert_eq!(log, ["1001x_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
        let log = handle_string_then_print(&mut world, &mut scripts, creature, "x_core");
        assert_eq!(
            log,
            [
                "1001x_core".to_owned(),
                format!("{creature:x}"),
                heard,
                format!("{creature:x}"),
                "after".to_owned()
            ]
        );
    }

    /// The module's event goes to CCModule::RunEventScript (0x005FE840 at 0x00658A4B): its script runs with the module as
    /// OBJECT_SELF and the event current, which it reads back.
    #[test]
    fn handle_event_string_runs_the_module_script() {
        let mut world = World::default();
        let module = world.module();
        let mut scripts = table(&["m_core"]);
        let log = handle_string_then_print(&mut world, &mut scripts, module, "m_core");
        assert_eq!(
            log,
            ["1001m_core".to_owned(), format!("{module:x}"), "after".to_owned()]
        );
    }

    /// DeliverEventScript (0x006985F0) fills the event's target of -1 with the creature before its script runs; the
    /// area's 0x0067BFB0 sets none.
    #[test]
    fn handle_event_string_delivery_fills_the_target_for_an_object_alone() {
        let target_printer = Script::assemble(
            "t_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TARGET,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut scripts = Table([("t_core".to_owned(), Arc::new(target_printer))].into_iter().collect());
        let log = handle_string_then_print(&mut world, &mut scripts, creature, "t_core");
        assert_eq!(log, [format!("{creature:x}"), "after".to_owned()]);
        let log = handle_string_then_print(&mut world, &mut scripts, area, "t_core");
        assert_eq!(log, [format!("{OBJECT_INVALID:x}"), "after".to_owned()]);
    }

    /// No object (`JZ` at 0x00658993), the party (which GetGameObjectById does not answer), a world map and a pin (no
    /// slot 0x18, neither type byte 4 nor 3: `JNZ` at 0x00658A1A) run nothing, named or own: the caller goes on.
    #[test]
    fn handle_event_string_on_the_party_a_map_a_pin_or_nothing_runs_nothing() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let party = world.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "m", OBJECT_INVALID, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        let mut scripts = table(&["x_core", "own_core"]);
        for object in [party, map, pin] {
            world.get_mut(object).unwrap().script = "own_core".into();
            assert_eq!(
                handle_string_then_print(&mut world, &mut scripts, object, "x_core"),
                ["after"]
            );
            assert_eq!(
                handle_string_then_print(&mut world, &mut scripts, object, ""),
                ["after"]
            );
        }
        assert_eq!(
            handle_string_then_print(&mut world, &mut scripts, 0x7777, "x_core"),
            ["after"]
        );
    }

    /// A script not in the install runs nothing, and the command returns 0 (0x00658A77): the caller goes on.
    #[test]
    fn handle_event_string_with_a_missing_script_goes_on() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&[]);
        let log = handle_string_then_print(&mut world, &mut scripts, area, "zz_missing");
        assert_eq!(
            log,
            [
                format!("no script zz_missing for event 1001 of {area}"),
                "after".to_owned()
            ]
        );
    }

    /// A first value that is not an event (0x00658931), or a second that is a resource, not a string (StackPopString at
    /// 0x0065895C), fails the script, -639 (0x0065894B, 0x00658976): nothing runs.
    #[test]
    fn handle_event_string_fails_on_wrong_arguments() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let cases = [
            vec![s("a_core"), Op::Const(Value::Int(1001))],
            vec![
                Op::Const(Value::Resource(Arc::from("a_core"))),
                Op::Const(Value::Int(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
            ],
        ];
        for mut ops in cases {
            ops.push(Op::Action {
                command: HANDLE_EVENT_STRING,
                args: 2,
            });
            ops.push(Op::Retn);
            let mut scripts = table(&["a_core"]);
            let mut machine = Machine::default();
            machine.caller = area;
            let mut functions = Functions::new(&mut world);
            functions.scripts = Some(&mut scripts);
            assert!(
                machine
                    .run(&Arc::new(Script::assemble("caller", ops)), &mut functions)
                    .is_err()
            );
            assert!(functions.log.is_empty(), "nothing ran: {:?}", functions.log);
        }
    }

    /// The module's id (Attribute::Get at +4, 0x005FE85E) is the owner RunScript runs the script for: OBJECT_SELF.
    #[test]
    fn module_run_event_script_runs_for_the_module() {
        let mut world = World::default();
        let module = world.module();
        let me = Script::assemble(
            "m_self",
            vec![
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("m_self".to_owned(), Arc::new(me))].into_iter().collect());
        let log = handle_then_print(&mut world, &mut scripts, module, "m_self");
        assert_eq!(log, [format!("{module:x}"), "after".to_owned()]);
    }

    /// RunScript (0x00A31E70) runs nothing for an empty name (its `+0x14` length 0) or one `LoadScript` cannot load; the
    /// call at 0x005FE86F is followed by the free flag's compare (0x005FE874), EAX overwritten, so the calling script goes on.
    #[test]
    fn module_run_event_script_with_no_script_goes_on() {
        let mut world = World::default();
        let module = world.module();
        let mut scripts = table(&["m_core"]);
        let log = handle_then_print(&mut world, &mut scripts, module, "");
        assert_eq!(log, ["after".to_owned()]);
        let log = handle_then_print(&mut world, &mut scripts, module, "zz_missing");
        assert_eq!(
            log,
            [
                format!("no script zz_missing for event 1001 of {module}"),
                "after".to_owned()
            ]
        );
    }

    /// 0x005FE840 calls RunScript alone: no gate (a type the module switched off still runs) and no listeners told.
    #[test]
    fn module_run_event_script_has_no_gate_and_no_listeners() {
        let mut world = World::default();
        let module = world.module();
        let listener = world.add(ObjectType::Creature, "l", "l", module, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.listen(module, listener, 1001);
        world.set_event_enabled(module, 1001, false);
        let mut scripts = table(&["m_core", "l_core"]);
        let log = handle_then_print(&mut world, &mut scripts, module, "m_core");
        assert_eq!(
            log,
            ["1001m_core".to_owned(), format!("{module:x}"), "after".to_owned()]
        );
    }

    /// `Resources::Find` (0x004D5BA0) gives back the resource a name the install has, loaded (FindNoWait, WaitLoaded, the
    /// copy, 0x004D5C26-0x004D5C64): the script it names runs, and the caller goes on.
    #[test]
    fn resources_find_gives_back_a_script_the_install_has() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["b_core"]);
        let log = handle_then_print(&mut world, &mut scripts, area, "b_core");
        assert_eq!(log, ["1001b_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// An empty name finds nothing (FindNoWait 0x004D5A5D): with OBJECT_SELF's own script empty, nothing runs, nothing is
    /// missed, and the caller goes on.
    #[test]
    fn resources_find_finds_nothing_for_an_empty_name() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        let log = handle_then_print(&mut world, &mut scripts, area, "");
        assert_eq!(log, ["after".to_owned()]);
    }

    /// A name the install does not have finds nothing (a null handle, WaitLoaded skipped at 0x004D5C4A): nothing runs and
    /// the caller goes on.
    #[test]
    fn resources_find_finds_nothing_for_a_name_the_install_lacks() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        let log = handle_then_print(&mut world, &mut scripts, area, "b_core");
        assert_eq!(
            log,
            [format!("no script b_core for event 1001 of {area}"), "after".to_owned()]
        );
    }

    /// engineevents.gda: rules_core for APPLY_EFFECT (33), as the shipped table has it.
    struct EngineEvents;

    impl crate::world::game::Data for EngineEvents {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 114 && column == "Script").then(|| if row == 33 { "rules_core" } else { "" }.to_owned())
        }
    }

    fn signal(world: &mut World, target: u32, kind: i32) {
        let mut e = EventData::new(kind);
        e.target = target;
        let at = world.now;
        world.queue(Queued {
            at,
            event: e,
            script: None,
        });
    }

    /// Listeners (DAOLib dev/script_commands/events.md): each registration hears once, after the
    /// target's script, an EVENT_TYPE_LISTENER from the target and nothing else; LISTENER itself
    /// and types from 105 are not taken; a target that switched the type off, or has no script,
    /// tells no one.
    #[test]
    fn listeners_hear_a_listener_event_after_the_target() {
        let mut world = World::default();
        let target = world.add(ObjectType::Creature, "t", "t", world.module(), Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", world.module(), Vec3::ZERO);
        world.get_mut(target).unwrap().script = "t_core".into();
        world.get_mut(listener).unwrap().script = "l_core".into();
        let mut scripts = table(&["t_core", "l_core"]);
        let register = |w: &mut World, kind: i32| {
            crate::game::combat::tests::call(
                w,
                target,
                124,
                &[Value::Object(target), Value::Object(listener), Value::Int(kind)],
            );
        };
        register(&mut world, 5);
        register(&mut world, 5);
        register(&mut world, 21);
        register(&mut world, 1001);
        signal(&mut world, target, 5);
        let done = dispatch(&mut world, &mut scripts, None);
        let t = format!("{target:x}");
        assert_eq!(done.log, ["5t_core", "ffffffff", "21l_core", &t, "21l_core", &t]);
        signal(&mut world, target, 1001);
        assert_eq!(dispatch(&mut world, &mut scripts, None).log, ["1001t_core", "ffffffff"]);
        // Unregistered: every registration taken off.
        crate::game::combat::tests::call(
            &mut world,
            target,
            125,
            &[Value::Object(target), Value::Object(listener), Value::Int(5)],
        );
        signal(&mut world, target, 5);
        assert_eq!(dispatch(&mut world, &mut scripts, None).log, ["5t_core", "ffffffff"]);
        // Switched off at the target: neither it nor its listener runs.
        register(&mut world, 5);
        world.get_mut(target).unwrap().disabled_events.insert(5);
        signal(&mut world, target, 5);
        assert!(dispatch(&mut world, &mut scripts, None).log.is_empty());
        // No script at the target: no one told.
        world.get_mut(target).unwrap().disabled_events.clear();
        world.get_mut(target).unwrap().script.clear();
        signal(&mut world, target, 5);
        assert!(dispatch(&mut world, &mut scripts, None).log.is_empty());
    }

    /// engineevents.gda's script wins over the object's (RunEventScript, events.md).
    #[test]
    fn engine_events_go_to_the_tables_script() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(c).unwrap().script = "creature_core".into();
        let mut scripts = table(&["creature_core", "rules_core"]);
        signal(&mut world, c, 33);
        signal(&mut world, c, 3);
        let done = dispatch(&mut world, &mut scripts, Some(&EngineEvents));
        assert_eq!(done.log, ["33rules_core", "ffffffff", "3creature_core", "ffffffff"]);
        // At once too (run_on_object).
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&EngineEvents);
        f.run_on_object(c, EventData::new(33)).unwrap();
        assert_eq!(f.log, ["33rules_core", "ffffffff"]);
    }

    /// `AIMaster::DeliverNow` (0x0064AD80) as Paragon makes it: `run_event_script` with a script runner, the event to
    /// `receiver`. What the receiver's scripts printed.
    fn deliver_now(world: &mut World, scripts: &mut Table, receiver: u32, event: EventData) -> Vec<String> {
        let mut f = Functions::new(world);
        f.scripts = Some(scripts);
        f.run_event_script(receiver, event);
        f.log
    }

    /// A script printing its event's integer 0.
    fn int_printer(name: &str) -> Script {
        Script::assemble(
            name,
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        )
    }

    /// DeliverNow calls ProcessEvent (0x0064A8C0) directly at 0x0064AE06, which finds the receiver by its id (+0x10,
    /// 0x0064A90C) and runs its handler: the receiver's script has run when the call returns, and only the receiver's.
    #[test]
    fn deliver_now_0x0064ad80_runs_the_receivers_script_inside_the_call() {
        let mut world = World::default();
        let receiver = world.add(ObjectType::Creature, "r", "r", world.module(), Vec3::ZERO);
        let other = world.add(ObjectType::Creature, "o", "o", world.module(), Vec3::ZERO);
        world.get_mut(receiver).unwrap().script = "r_core".into();
        world.get_mut(other).unwrap().script = "o_core".into();
        let mut scripts = table(&["r_core", "o_core"]);
        let log = deliver_now(&mut world, &mut scripts, receiver, EventData::new(1003));
        assert_eq!(log, ["1003r_core".to_owned(), "ffffffff".to_owned()]);
    }

    /// DeliverNow puts nothing on the AI master's queue (no AddEventDeltaTime, only ProcessEvent at 0x0064AE06), so the event
    /// is delivered even while the world is held, and nothing is left waiting.
    #[test]
    fn deliver_now_0x0064ad80_queues_nothing_and_runs_while_the_world_is_held() {
        let mut world = World::default();
        let receiver = world.add(ObjectType::Creature, "r", "r", world.module(), Vec3::ZERO);
        world.get_mut(receiver).unwrap().script = "r_core".into();
        let mut scripts = table(&["r_core"]);
        world.set_held(true);
        let log = deliver_now(&mut world, &mut scripts, receiver, EventData::new(1003));
        assert_eq!(log, ["1003r_core".to_owned(), "ffffffff".to_owned()]);
        assert_eq!(world.waiting(), 0);
        assert!(world.pending_events().is_empty());
    }

    /// An event already queued and due now waits for the queue's drain (`AIMaster::UpdateState` 0x0064AE30); one delivered
    /// at once runs inside the call, ahead of it, and leaves it on the queue.
    #[test]
    fn deliver_now_0x0064ad80_runs_ahead_of_an_event_queued_for_now() {
        let mut world = World::default();
        let receiver = world.add(ObjectType::Creature, "r", "r", world.module(), Vec3::ZERO);
        world.get_mut(receiver).unwrap().script = "r_core".into();
        let mut scripts = table(&["r_core"]);
        signal(&mut world, receiver, 1002);
        let log = deliver_now(&mut world, &mut scripts, receiver, EventData::new(1003));
        assert_eq!(log, ["1003r_core".to_owned(), "ffffffff".to_owned()]);
        assert_eq!(world.waiting(), 1);
        let done = dispatch(&mut world, &mut scripts, None);
        assert_eq!(done.log, ["1002r_core", "ffffffff"]);
    }

    /// The creator (+0xC, 0x0064ADDF), the type (+0x14, 0x0064ADED) and the data (+0x18, 0x0064ADF4) reach the receiver's
    /// handler as the caller gave them (ProcessEvent passes them on, 0x0064A945..0x0064A950).
    #[test]
    fn deliver_now_0x0064ad80_passes_the_creator_type_and_data_on() {
        let mut world = World::default();
        let receiver = world.add(ObjectType::Creature, "r", "r", world.module(), Vec3::ZERO);
        let creator = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(receiver).unwrap().script = "r_core".into();
        let mut scripts = table(&["r_core"]);
        let mut event = EventData::new(1005);
        event.creator = creator;
        let log = deliver_now(&mut world, &mut scripts, receiver, event);
        assert_eq!(log, ["1005r_core".to_owned(), format!("{creator:x}")]);

        world.get_mut(receiver).unwrap().script = "d_core".into();
        let mut scripts = Table(
            [("d_core".to_owned(), Arc::new(int_printer("d_core")))]
                .into_iter()
                .collect(),
        );
        let mut event = EventData::new(1005);
        event.ints = vec![42];
        let log = deliver_now(&mut world, &mut scripts, receiver, event);
        assert_eq!(log, ["42"]);
    }

    /// A receiver id that names no object delivers nothing (GetGameObjectById null at 0x0064A915, to 0x0064A9B5, which only
    /// frees the data): no script runs, and the event is not queued for later either.
    #[test]
    fn deliver_now_0x0064ad80_to_no_object_runs_nothing() {
        let mut world = World::default();
        let creature = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "c_core".into();
        let mut scripts = table(&["c_core"]);
        let gone = world.add(ObjectType::Creature, "g", "g", world.module(), Vec3::ZERO);
        world.get_mut(gone).unwrap().script = "c_core".into();
        world.destroy(gone);
        let log = deliver_now(&mut world, &mut scripts, gone, EventData::new(1003));
        assert!(log.is_empty(), "{log:?}");
        assert_eq!(world.waiting(), 0);
    }

    /// A receiver with no handler, the party here, runs nothing: ProcessEvent's cast (slot 0x18, 0x0064A91D) answers none and
    /// its type is neither an area's (0x0064A95F) nor the module's, so the event is only freed (0x0064A9BF). The same holds
    /// when the queue delivers it.
    #[test]
    fn deliver_now_0x0064ad80_to_a_receiver_with_no_handler_runs_nothing() {
        let mut world = World::default();
        let party = world.party();
        world.get_mut(party).unwrap().script = "p_core".into();
        let mut scripts = table(&["p_core"]);
        let log = deliver_now(&mut world, &mut scripts, party, EventData::new(1003));
        assert!(log.is_empty(), "{log:?}");
        assert_eq!(world.waiting(), 0);
        signal(&mut world, party, 1003);
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.log.is_empty(), "{:?}", done.log);
        assert_eq!(world.waiting(), 0);
    }

    /// An area receiver gets the event through its own script (ProcessEvent's type 4 branch, 0x0064A95C, to
    /// `CCArea::EventHandler` 0x0067F180), the module through its own (type 3, 0x0064A98A, `CCModule::EventHandler` 0x005FF850),
    /// inside the call.
    #[test]
    fn deliver_now_0x0064ad80_reaches_an_area_and_the_module_through_their_scripts() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let module = world.module();
        world.get_mut(area).unwrap().script = "a_core".into();
        world.get_mut(module).unwrap().script = "m_core".into();
        let mut scripts = table(&["a_core", "m_core"]);
        let log = deliver_now(&mut world, &mut scripts, area, EventData::new(1003));
        assert_eq!(log, ["1003a_core".to_owned(), "ffffffff".to_owned()]);
        let log = deliver_now(&mut world, &mut scripts, module, EventData::new(1003));
        assert_eq!(log, ["1003m_core".to_owned(), "ffffffff".to_owned()]);
        assert_eq!(world.waiting(), 0);
    }

    /// Deprecated_ExecuteScript runs the script with OBJECT_SELF invalid for a target that is
    /// not there, and nothing for a script that does not load (actionsys.md). A name with its
    /// extension does not load: the loader (0x00A2DC10) asks for "bark.ncs.ncs" (#44).
    #[test]
    fn a_script_executed_on_no_object() {
        let mut world = World::default();
        let mut scripts = table(&["bark"]);
        let script = |name: &str| {
            Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(Value::Object(0x1234)),
                    s(name),
                    Op::Action {
                        command: DEPRECATED_EXECUTE_SCRIPT,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ))
        };
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        Machine::default().run(&script("bark"), &mut functions).unwrap();
        assert_eq!(functions.log, ["0bark", "ffffffff"]);
        functions.log.clear();
        Machine::default().run(&script("nothing"), &mut functions).unwrap();
        assert!(functions.log.is_empty());
        Machine::default().run(&script("bark.ncs"), &mut functions).unwrap();
        assert!(functions.log.is_empty());
    }

    /// `Deprecated_ExecuteScript(name, target)` (0x00653DE0) with these cells, the name's on top, then a print of "after".
    fn execute_then_print(target: Value, name: Value) -> Arc<Script> {
        Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(target),
                Op::Const(name),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("after"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        ))
    }

    /// An empty name runs nothing (RunScript 0x00A31E70 leaves at once on the string's empty length, `JZ` at
    /// 0x00A31EAD), even where a script would load under it, and the caller goes on.
    #[test]
    fn execute_script_0x00653de0_an_empty_name_runs_nothing() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        let mut scripts = table(&[""]);
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        let script = execute_then_print(Value::Object(dog), Value::String(Arc::from("")));
        Machine::default().run(&script, &mut functions).unwrap();
        assert_eq!(functions.log, ["after"]);
    }

    /// The handler drops RunScript's answer (0x00653EA8, then `XOR EAX,EAX` at 0x00653ECC): a nested script that aborts
    /// ends alone, what it did before stays done, and the caller goes on.
    #[test]
    fn execute_script_0x00653de0_an_aborted_script_does_not_end_the_caller() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        // broken: prints "inner", then PrintString on an empty stack, a failed pop (-639) that aborts it.
        let broken = Script::assemble(
            "broken",
            vec![
                Op::Const(Value::Int(0)),
                s("inner"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("not reached"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("broken".to_owned(), Arc::new(broken))].into_iter().collect());
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        let script = execute_then_print(Value::Object(dog), Value::String(Arc::from("broken")));
        Machine::default().run(&script, &mut functions).unwrap();
        assert_eq!(functions.log.first().map(String::as_str), Some("inner"));
        assert_eq!(functions.log.last().map(String::as_str), Some("after"));
        assert!(!functions.log.iter().any(|l| l == "not reached"), "{:?}", functions.log);
    }

    /// The name is popped first (StackPopString 0x00653E2A), then the target (StackPopObject 0x00653E59): a cell of the
    /// wrong type in either fails the command (-639, 0x00653E44) and nothing runs.
    #[test]
    fn execute_script_0x00653de0_a_failed_pop_fails_the_command() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        let mut scripts = table(&["bark"]);
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        // The object where the name should be, the name where the object should be.
        let swapped = execute_then_print(Value::String(Arc::from("bark")), Value::Object(dog));
        assert!(Machine::default().run(&swapped, &mut functions).is_err());
        assert!(functions.log.is_empty(), "{:?}", functions.log);
        let not_an_object = execute_then_print(Value::Int(0), Value::String(Arc::from("bark")));
        assert!(Machine::default().run(&not_an_object, &mut functions).is_err());
        assert!(functions.log.is_empty(), "{:?}", functions.log);
    }

    /// The command pushes nothing, and what the nested script leaves on its stack does not reach the caller's (RunScript
    /// truncates back to its depth before the run, 0x00A3203F): the caller's cells under the arguments stay as they were.
    #[test]
    fn execute_script_0x00653de0_leaves_the_callers_stack_as_it_was() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        let litter = Script::assemble(
            "litter",
            vec![Op::Const(Value::Int(99)), Op::Const(Value::Int(98)), Op::Retn],
        );
        let mut scripts = Table([("litter".to_owned(), Arc::new(litter))].into_iter().collect());
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(Value::Object(dog)),
                s("litter"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(machine.stack(), [Value::Int(7)]);
    }

    /// A nested script that aborts with cells of its own on the stack has them cut by RunLoadedScript (0x00A31D00, the
    /// Truncate at 0x00A31DFE), RunScript answers 0 (`JNZ` at 0x00A3200D) and the handler answers 0 all the same
    /// (0x00653ECC): the caller's cell under the arguments is still there when it ends.
    #[test]
    fn execute_script_0x00653de0_an_aborted_script_leaves_the_callers_stack() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        // Two cells, then PrintString with an int on top: a failed pop.
        let broken = Script::assemble(
            "broken",
            vec![
                Op::Const(Value::Int(99)),
                Op::Const(Value::Int(98)),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("broken".to_owned(), Arc::new(broken))].into_iter().collect());
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(Value::Object(dog)),
                s("broken"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(machine.stack(), [Value::Int(7)]);
    }

    /// The machine has ten script slots (LoadScript 0x00A2DC10: the count at +0x64 raised, `CMP EAX,0xa` at 0x00A2DC53, -633
    /// past it): a script that executes itself runs in the nine slots under the first script's, the tenth load fails,
    /// RunScript answers 0 (`JNZ` at 0x00A31EEE) and each caller, the handler not reading that, goes on to its end.
    #[test]
    fn execute_script_0x00653de0_past_the_tenth_slot_runs_nothing_and_the_callers_go_on() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        // again: Deprecated_ExecuteScript("again", dog), then a print of "back".
        let again = Script::assemble(
            "again",
            vec![
                Op::Const(Value::Object(dog)),
                s("again"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("back"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("again".to_owned(), Arc::new(again))].into_iter().collect());
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        let script = execute_then_print(Value::Object(dog), Value::String(Arc::from("again")));
        Machine::default().run(&script, &mut functions).unwrap();
        assert_eq!(
            functions.log.iter().filter(|l| *l == "back").count(),
            9,
            "{:?}",
            functions.log
        );
        assert_eq!(functions.log.last().map(String::as_str), Some("after"));
    }

    /// `CVirtualMachine::RunScript` (0x00A31E70): an empty name (its length 0, `JZ` at 0x00A31EAD) runs nothing, and the
    /// caller goes on.
    #[test]
    fn run_script_0x00a31ead_an_empty_name_runs_nothing() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        let mut scripts = table(&["bark"]);
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        let script = execute_then_print(Value::Object(dog), Value::String(Arc::from("")));
        Machine::default().run(&script, &mut functions).unwrap();
        assert_eq!(functions.log, ["after"]);
    }

    /// LoadScript (0x00A2DC10) lowers the count it raised whenever a load is refused (0x00A2DCE4) and as each run ends: after
    /// a run that met the ten-slot limit, the next run has all ten again, and its self-executing script nests nine times
    /// as the first did.
    #[test]
    fn load_script_0x00a2dc10_a_refused_load_leaves_the_slots_for_the_next_run() {
        let mut world = World::default();
        let dog = world.add(ObjectType::Creature, "dog", "dog", world.module(), Vec3::ZERO);
        let again = Script::assemble(
            "again",
            vec![
                Op::Const(Value::Object(dog)),
                s("again"),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("back"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("again".to_owned(), Arc::new(again))].into_iter().collect());
        let mut functions = Functions::new(&mut world);
        functions.scripts = Some(&mut scripts);
        let script = execute_then_print(Value::Object(dog), Value::String(Arc::from("again")));
        for _ in 0..2 {
            functions.log.clear();
            Machine::default().run(&script, &mut functions).unwrap();
            assert_eq!(
                functions.log.iter().filter(|l| *l == "back").count(),
                9,
                "{:?}",
                functions.log
            );
        }
    }

    /// SetEventInteger with -1 empties the list (the exe's unsigned resize); lower indices change
    /// nothing.
    #[test]
    fn negative_event_indices() {
        let mut world = World::default();
        let mut e = EventData::new(5);
        e.ints = vec![1, 2];
        let v = Functions::new(&mut world).event_value(e);
        let call = |w: &mut World, ev: Value, index: i32| {
            let out = crate::game::combat::tests::call(w, 0, 114, &[ev, Value::Int(index), Value::Int(9)]);
            match out[0] {
                Value::Engine(Engine { id, .. }) => match w.engine(id) {
                    Some(EngineData::Event(e)) => e.ints.clone(),
                    _ => panic!(),
                },
                _ => panic!(),
            }
        };
        assert_eq!(call(&mut world, v.clone(), -2), [1, 2]);
        assert_eq!(call(&mut world, v.clone(), -1), Vec::<i32>::new());
        assert_eq!(call(&mut world, v, 3), [1, 2, 0, 9]);
    }

    /// SetEventFloat (0x006508F0, through `CDataArrays::SetFloat` 0x00A5B7D0) of `value` at `index` on `ev`: the event it
    /// answers, and its floats.
    fn set_event_float(w: &mut World, ev: Value, index: i32, value: f32) -> (Value, Vec<f32>) {
        let out =
            crate::game::combat::tests::call(w, 0, SET_EVENT_FLOAT, &[ev, Value::Int(index), Value::Float(value)]);
        let ev = out[0].clone();
        let floats = match ev {
            Value::Engine(Engine { id, .. }) => match w.engine(id) {
                Some(EngineData::Event(e)) => e.floats.clone(),
                other => panic!("{other:?}"),
            },
            ref other => panic!("{other:?}"),
        };
        (ev, floats)
    }

    /// GetEventFloat (0x00650860) of `ev` at `index`.
    fn get_event_float(w: &mut World, ev: &Value, index: i32) -> Value {
        crate::game::combat::tests::call(w, 0, GET_EVENT_FLOAT, &[ev.clone(), Value::Int(index)]).remove(0)
    }

    /// SetFloat on a holder with no float list makes one and stores into it (0x00A5B7F5-0x00A5B82A).
    #[test]
    fn set_float_makes_the_list_on_the_first_set() {
        let mut world = World::default();
        let ev = Functions::new(&mut world).event_value(EventData::new(5));
        let (ev, floats) = set_event_float(&mut world, ev, 0, 1.5);
        assert_eq!(floats, [1.5]);
        assert_eq!(get_event_float(&mut world, &ev, 0), Value::Float(1.5));
    }

    /// An index inside the list replaces the float there alone, the size kept (0x00A5B849 JC, the store at 0x00A5B878).
    #[test]
    fn set_float_replaces_inside_the_list() {
        let mut world = World::default();
        let mut e = EventData::new(5);
        e.floats = vec![1.0, 2.0, 3.0];
        let ev = Functions::new(&mut world).event_value(e);
        let (_, floats) = set_event_float(&mut world, ev, 1, 9.5);
        assert_eq!(floats, [1.0, 9.5, 3.0]);
    }

    /// An index at or past the end grows the list to index + 1, the floats before it kept and the new slots between 0.0
    /// (the resize at 0x00A5B84F), and stores at the index.
    #[test]
    fn set_float_grows_to_the_index_with_zeros() {
        let mut world = World::default();
        let mut e = EventData::new(5);
        e.floats = vec![1.0, 2.0];
        let ev = Functions::new(&mut world).event_value(e);
        let (ev, floats) = set_event_float(&mut world, ev, 2, 3.0);
        assert_eq!(floats, [1.0, 2.0, 3.0]);
        let (ev, floats) = set_event_float(&mut world, ev, 5, 6.0);
        assert_eq!(floats, [1.0, 2.0, 3.0, 0.0, 0.0, 6.0]);
        assert_eq!(get_event_float(&mut world, &ev, 4), Value::Float(0.0));
    }

    /// Index -1 resizes the list to 0 (index + 1 wraps, 0x00A5B84B) and the float goes to the dummy (0x00A5B86F): the list is
    /// empty, and every index reads back 0.0.
    #[test]
    fn set_float_at_minus_one_empties_the_list_and_loses_the_float() {
        let mut world = World::default();
        let mut e = EventData::new(5);
        e.floats = vec![1.0, 2.0];
        let ev = Functions::new(&mut world).event_value(e);
        let (ev, floats) = set_event_float(&mut world, ev, -1, 7.0);
        assert!(floats.is_empty());
        for i in [-1, 0, 1] {
            assert_eq!(get_event_float(&mut world, &ev, i), Value::Float(0.0));
        }
    }

    /// Runs `SetEventFloat(event, index, value)` (0x006508F0) with the three cells pushed as given, the event's on top.
    fn run_set_event_float(
        world: &mut World,
        event: Value,
        index: Value,
        value: Value,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(value),
                Op::Const(index),
                Op::Const(event),
                Op::Action {
                    command: SET_EVENT_FLOAT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// 0x006508F0: the event is popped first (0x006508FF), then the index int (0x0065091E), then the value float
    /// (StackPopFloat at 0x00650932); a cell of the wrong type at any of them fails the command.
    #[test]
    fn set_event_float_0x006508f0_pops_the_event_the_index_then_the_float() {
        let mut world = World::default();
        let ev = Functions::new(&mut world).event_value(EventData::new(5));
        let (_, floats) = set_event_float(&mut world, ev.clone(), 1, 2.5);
        assert_eq!(floats, [0.0, 2.5]);
        assert!(run_set_event_float(&mut world, I(1), ev.clone(), F(2.5)).is_err());
        assert!(run_set_event_float(&mut world, ev.clone(), F(1.0), F(2.5)).is_err());
        assert!(run_set_event_float(&mut world, ev, I(1), I(2)).is_err());
    }

    /// 0x006508F0: the pushed event is the copy with the float stored (SetFloat at 0x0065094C), its type, creator, target and
    /// other lists as they were.
    #[test]
    fn set_event_float_0x006508f0_stores_the_float_in_a_copy() {
        let mut world = World::default();
        let mut start = EventData::new(1001);
        start.creator = 7;
        start.target = 9;
        start.ints = vec![1, 2];
        start.floats = vec![0.5, 1.5];
        start.objects = vec![4];
        start.strings = vec!["a".into()];
        let ev = Functions::new(&mut world).event_value(start.clone());
        let (out, _) = set_event_float(&mut world, ev, 0, -3.0);
        let Value::Engine(Engine { id, .. }) = out else {
            panic!("{out:?}")
        };
        let Some(EngineData::Event(got)) = world.engine(id) else {
            panic!("no event")
        };
        let mut want = start;
        want.floats = vec![-3.0, 1.5];
        assert_eq!(*got, want);
    }

    /// 0x006508F0: the write goes to the popped copy, so the event passed in still reads its old floats.
    #[test]
    fn set_event_float_0x006508f0_leaves_the_passed_event_unchanged() {
        let mut world = World::default();
        let mut e = EventData::new(5);
        e.floats = vec![1.0, 2.0];
        let ev = Functions::new(&mut world).event_value(e);
        let (out, floats) = set_event_float(&mut world, ev.clone(), 1, 8.0);
        assert_eq!(floats, [1.0, 8.0]);
        assert_eq!(get_event_float(&mut world, &ev, 1), Value::Float(2.0));
        assert_eq!(get_event_float(&mut world, &out, 1), Value::Float(8.0));
    }

    #[test]
    fn conversions() {
        assert_eq!(leading_int("  -42abc"), -42);
        assert_eq!(leading_int("x"), 0);
    }

    /// `ScriptCommand::GETMODULE` (0x00669850): nothing popped, one object pushed (StackPushObject at 0x00669874).
    #[test]
    fn get_module_0x00669850_pops_nothing_and_pushes_one_object() {
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(I(7));
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::GET_MODULE,
            0,
        )
        .unwrap();
        assert_eq!(machine.stack(), [I(7), O(world.module())]);
    }

    /// 0x00669866: the id pushed is the module's own, a valid object (IsObjectValid answers 1), not OBJECT_INVALID.
    #[test]
    fn get_module_0x00669850_pushes_the_modules_own_id() {
        let mut world = World::default();
        let module = world.module();
        assert_ne!(module, crate::scripting::value::OBJECT_INVALID);
        let mut machine = Machine::default();
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::GET_MODULE,
            0,
        )
        .unwrap();
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::IS_OBJECT_VALID,
            1,
        )
        .unwrap();
        assert_eq!(machine.stack(), [I(1)]);
        assert_eq!(world.get(module).map(|o| o.kind), Some(ObjectType::Module));
    }

    /// The id comes from `CClientExoApp::GetModule` (0x0066985A) and the module's +4 attribute (0x00669866) alone; the
    /// handler takes nothing from its command object (ECX is loaded from 0x00C327EC at 0x00669850): every caller is
    /// answered the same id.
    #[test]
    fn get_module_0x00669850_is_the_same_whoever_calls() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let module = w.module();
        for caller in [hero, area, module, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(
                crate::test_support::call(&mut w, caller, crate::scripting::commands::GET_MODULE, &[]),
                [O(module)],
                "{caller}"
            );
        }
    }

    /// FloatToString run on a stack (the last cell on top) with three arguments: its answer and the stack it leaves.
    fn float_to_string_command(stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut world = World::default();
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v.clone());
        }
        let answer = Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::FLOAT_TO_STRING,
            3,
        );
        (answer, machine.stack().to_vec())
    }

    /// The string FloatToString pushes for a float, a width and a count of decimals.
    fn float_to_string_text(f: f32, width: i32, decimals: i32) -> String {
        let (answer, stack) = float_to_string_command(&[I(decimals), I(width), F(f)]);
        assert_eq!(answer, Ok(()));
        match &stack[..] {
            [Value::String(s)] => s.to_string(),
            other => panic!("FloatToString left {other:?}"),
        }
    }

    /// An infinity's digits are `$I10_OUTPUT`'s "1#INF" (0x009071FF), the point after the '1': padded with '0' past the
    /// name, and where the precision cuts it the last character kept is raised by one if the next is '5' or more, as a
    /// digit is ('F' raises 'N' to 'O', 'N' raises 'I' to 'J', 'I' raises '#' to '$'; '#' raises nothing).
    #[test]
    fn float_to_string_0x00669100_writes_an_infinity_as_the_crt_names_it() {
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 6), "1.#INF00");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 4), "1.#INF");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 3), "1.#IO");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 2), "1.#J");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 1), "1.$");
        assert_eq!(float_to_string_text(f32::INFINITY, 0, 0), "1");
        assert_eq!(float_to_string_text(f32::NEG_INFINITY, 0, 6), "-1.#INF00");
        assert_eq!(float_to_string_text(f32::INFINITY, 10, 4), "    1.#INF");
    }

    /// A NaN's digits (0x009071FF): "1#IND" for the x87's indefinite (the sign and the quiet bit alone, 0x00907302),
    /// "1#QNAN" for any other, a signalling one too (the `FLD` at 0x00669218 quiets it).
    #[test]
    fn float_to_string_0x00669100_writes_a_nan_as_the_crt_names_it() {
        let indefinite = f32::from_bits(X87_INDEFINITE);
        assert_eq!(float_to_string_text(indefinite, 0, 6), "-1.#IND00");
        assert_eq!(float_to_string_text(indefinite, 0, 4), "-1.#IND");
        assert_eq!(float_to_string_text(indefinite, 0, 3), "-1.#IO");
        let quiet = f32::from_bits(0x7FC0_0000);
        assert_eq!(float_to_string_text(quiet, 0, 6), "1.#QNAN0");
        assert_eq!(float_to_string_text(quiet, 0, 4), "1.#QNB");
        assert_eq!(float_to_string_text(quiet, 0, 2), "1.#R");
        assert_eq!(float_to_string_text(f32::from_bits(0xFFC0_0001), 0, 5), "-1.#QNAN");
        assert_eq!(float_to_string_text(f32::from_bits(0x7F80_0001), 0, 5), "1.#QNAN");
    }

    /// `ScriptCommand::FLOATTOSTRING` (0x00669100): the float, then the width, then the decimals popped (0x00669157,
    /// 0x00669193, 0x006691A7), and one string pushed (0x0066923B).
    #[test]
    fn float_to_string_0x00669100_pops_float_width_decimals_and_pushes_the_text() {
        let (answer, stack) = float_to_string_command(&[I(7), I(1), I(6), F(2.25)]);
        assert!(answer.is_ok());
        assert_eq!(stack, [I(7), Value::String(Arc::from("   2.3"))]);
    }

    /// 0x006691B4-0x006691C6: the width is held to 0..=18.
    #[test]
    fn float_to_string_0x00669100_clamps_the_width() {
        let widest = FLOAT_TO_STRING_MAX_WIDTH as usize;
        assert_eq!(float_to_string_text(1.0, 25, 0), format!("{:>widest$}", "1"));
        assert_eq!(float_to_string_text(1.0, 25, 0).len(), widest);
        assert_eq!(float_to_string_text(1.0, -5, 2), "1.00");
    }

    /// 0x006691CE-0x006691E0: the decimals are held to 0..=9; none writes no point.
    #[test]
    fn float_to_string_0x00669100_clamps_the_decimals() {
        let most = FLOAT_TO_STRING_MAX_DECIMALS as usize;
        assert_eq!(
            float_to_string_text(0.5, 0, 12),
            format!("0.{}", "5".to_owned() + &"0".repeat(most - 1))
        );
        assert_eq!(float_to_string_text(1.0, 0, -3), "1");
    }

    /// The `%Nf` field: right-aligned with spaces, a longer text written whole, a width of 0 padding nothing.
    #[test]
    fn float_to_string_0x00669100_right_aligns_in_the_width() {
        assert_eq!(float_to_string_text(1.5, 6, 2), "  1.50");
        assert_eq!(float_to_string_text(123.25, 2, 2), "123.25");
        assert_eq!(float_to_string_text(1.5, 0, 1), "1.5");
    }

    /// The CRT's `__fptostr` (0x00903479) rounds by the next digit alone, 5 or more away from zero: a tie rounds up.
    #[test]
    fn float_to_string_0x00669100_rounds_a_tie_away_from_zero() {
        assert_eq!(float_to_string_text(0.5, 0, 0), "1");
        assert_eq!(float_to_string_text(2.5, 0, 0), "3");
        assert_eq!(float_to_string_text(0.125, 0, 2), "0.13");
        assert_eq!(float_to_string_text(-0.5, 0, 0), "-1");
    }

    /// `_fltout2` takes [`CRT_SIGNIFICANT_DIGITS`] digits of the double: 1e20 as a float is 100000002004087734272, written
    /// with zeros past its 17th digit.
    #[test]
    fn float_to_string_0x00669100_writes_zeros_past_17_digits() {
        assert_eq!(CRT_SIGNIFICANT_DIGITS, 17);
        assert_eq!(float_to_string_text(1e20, 0, 0), "100000002004087730000");
    }

    /// The sign is the sign bit's: a negative value rounding to nothing keeps its '-'.
    #[test]
    fn float_to_string_0x00669100_keeps_the_sign_of_a_negative_rounding_to_nothing() {
        assert_eq!(float_to_string_text(-0.001, 0, 2), "-0.00");
    }

    /// A carry through every digit kept adds a place, also from no digit kept at all.
    #[test]
    fn float_to_string_0x00669100_carries_into_a_new_place() {
        assert_eq!(float_to_string_text(9.996, 0, 2), "10.00");
        assert_eq!(float_to_string_text(0.006, 0, 2), "0.01");
    }

    /// 0x0066915E, 0x0066919A, 0x006691AE: a pop of the wrong type fails the command (-639), and no string is pushed.
    #[test]
    fn float_to_string_0x00669100_fails_on_a_wrong_type_and_pushes_nothing() {
        for stack in [
            vec![I(1), I(6), I(3)],
            vec![I(1), F(6.0), F(2.0)],
            vec![F(1.0), I(6), F(2.0)],
        ] {
            let (answer, left) = float_to_string_command(&stack);
            assert!(answer.is_err(), "{stack:?}");
            assert!(!left.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        }
    }

    #[test]
    fn a_local_is_set_only_where_declared_when_the_host_declares_first() {
        // SetLocalInt creates nothing in the exe (create 0, 0x00703BF0; vars.md): a template's VarTable declares every
        // name, and a set of another is dropped. The host turns that on once it loads the declarations.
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
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.ints.insert("KNOWN".into(), 1);
        let set = |name: &str, data: Option<&dyn crate::world::game::Data>, world: &mut World| {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(Value::Int(7)),
                    s(name),
                    Op::Const(Value::Object(c)),
                    Op::Action {
                        command: SET_LOCAL_INT,
                        args: 3,
                    },
                    Op::Retn,
                ],
            ));
            let mut f = Functions::new(world);
            f.data = data;
            Machine::default().run(&script, &mut f).unwrap();
        };
        set("NEW", Some(&Declared), &mut world);
        assert!(!world.get(c).unwrap().locals.ints.contains_key("NEW"));
        set("KNOWN", Some(&Declared), &mut world);
        assert_eq!(world.get(c).unwrap().locals.ints["KNOWN"], 7);
        set("NEW", None, &mut world);
        assert_eq!(world.get(c).unwrap().locals.ints["NEW"], 7);
    }

    #[test]
    fn chargen_clear_ability_list_0x0066a0d0_takes_kind_zero_for_one_argument() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let out = crate::test_support::call(&mut w, hero, CHAR_GEN_CLEAR_ABILITY_LIST, &[Value::Object(hero)]);
        assert!(out.is_empty(), "{out:?}");
    }

    mod script_command_arguments {
        use crate::math::Vec3;
        use crate::scripting::commands::{
            COMMAND_DEATH_BLOW, GET_ABILITY_LIST, GET_COMMAND_OBJECT, GET_CREATURES_IN_MELEE_RING,
            GET_ITEMS_IN_INVENTORY, GET_NEAREST_OBJECT_TO_LOCATION, GET_OBJECTS_IN_AREA, GET_TEAM,
            LOCATION as LOCATION_COMMAND, SET_COMMAND_OBJECT, VECTOR,
        };
        use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        use crate::test_support::{call, creature, world};
        use std::sync::Arc;

        const OBJECT_TYPE_CREATURE: i32 = 32;

        const OBJECT_INVALID_ID: u32 = crate::scripting::value::OBJECT_INVALID;

        const TEAM: i32 = 7;

        fn ids(v: &[Value]) -> Vec<u32> {
            match v {
                [Value::Array(_, items)] => items
                    .to_vec()
                    .iter()
                    .map(|i| if let O(o) = i { *o } else { panic!("not an object") })
                    .collect(),
                other => panic!("not one array: {other:?}"),
            }
        }

        /// GetTeam 0x0066E570: the type is popped only for more than 1 argument (0x0066E5D6), else creature, and only the module's
        /// current area's team is listed (0x0066E638 CurrentArea, CCArea::GetTeam).
        #[test]
        fn get_team_0x0066e570_defaults_to_creatures_in_the_current_area() {
            let (mut w, area) = world();
            let other = w.add(
                crate::world::state::object::ObjectType::Area,
                "b",
                "b",
                w.module(),
                Vec3::ZERO,
            );
            let here = creature(&mut w, area, 0, Vec3::ZERO);
            let there = creature(&mut w, other, 0, Vec3::ZERO);
            for c in [here, there] {
                w.get_mut(c).unwrap().state.insert("team", TEAM);
            }
            let hero = w.hero();
            assert_eq!(ids(&call(&mut w, hero, GET_TEAM, &[I(TEAM)])), [here]);
            assert_eq!(
                ids(&call(&mut w, hero, GET_TEAM, &[I(TEAM), I(OBJECT_TYPE_CREATURE)])),
                [here]
            );
        }

        /// CommandDeathBlow 0x0066E860: a third argument is an object that replaces the target (0x0066E8DF).
        #[test]
        fn command_death_blow_0x0066e860_pops_the_optional_replacing_target() {
            let (mut w, area) = world();
            let a = creature(&mut w, area, 0, Vec3::ZERO);
            let b = creature(&mut w, area, 0, Vec3::ZERO);
            let hero = w.hero();
            let got = call(&mut w, hero, COMMAND_DEATH_BLOW, &[O(a), I(1), O(b)]);
            assert_eq!(got.len(), 1, "the command alone is left");
            let target = call(&mut w, hero, GET_COMMAND_OBJECT, &[got[0].clone(), I(0)]);
            assert_eq!(target, [O(b)]);
        }

        /// SetCommandObject 0x0066EFC0: a negative index clears the objects and returns the command (the call at 0x0066F03D:
        /// `CDataArrays::SetObject` 0x00A5B950 takes the index as unsigned, so its `resize(index + 1)` is `resize(0)`).
        #[test]
        fn set_command_object_0x0066efc0_negative_index_clears_and_returns_the_command() {
            let (mut w, area) = world();
            let a = creature(&mut w, area, 0, Vec3::ZERO);
            let hero = w.hero();
            let cmd = call(&mut w, hero, COMMAND_DEATH_BLOW, &[O(a), I(0)]).remove(0);
            let back = call(&mut w, hero, SET_COMMAND_OBJECT, &[cmd, O(a), I(-1)]).remove(0);
            assert!(matches!(back, Value::Engine(_)), "the command is returned");
            assert_eq!(
                call(&mut w, hero, GET_COMMAND_OBJECT, &[back, I(0)]),
                [O(OBJECT_INVALID_ID)]
            );
        }

        /// GetCreaturesInMeleeRing 0x006712F0: the ring is popped for more than 4 arguments alone (0x006713A1), and the hostile
        /// filter runs for a flag of exactly 1 (0x0067143E).
        #[test]
        fn get_creatures_in_melee_ring_0x006712f0_ring_is_optional() {
            let (mut w, area) = world();
            let a = creature(&mut w, area, 0, Vec3::ZERO);
            let got = call(&mut w, a, GET_CREATURES_IN_MELEE_RING, &[O(a), F(0.0), F(360.0), I(2)]);
            assert!(matches!(got.as_slice(), [Value::Array(_, _)]));
        }

        /// GetItemsInInventory 0x00672410: bIgnorePlotItems is popped for more than 4 arguments alone (0x006724F7).
        #[test]
        fn get_items_in_inventory_0x00672410_plot_flag_is_optional() {
            let (mut w, area) = world();
            let a = creature(&mut w, area, 0, Vec3::ZERO);
            let got = call(
                &mut w,
                a,
                GET_ITEMS_IN_INVENTORY,
                &[O(a), I(0), I(0), Value::String(Arc::from(""))],
            );
            assert!(matches!(got.as_slice(), [Value::Array(_, _)]));
        }

        /// GetObjectsInArea 0x00672CC0: the tag is popped for more than 1 argument alone (0x00672D3A).
        #[test]
        fn get_objects_in_area_0x00672cc0_tag_is_optional() {
            let (mut w, area) = world();
            let a = creature(&mut w, area, 0, Vec3::ZERO);
            let got = call(&mut w, a, GET_OBJECTS_IN_AREA, &[O(area)]);
            assert!(ids(&got).contains(&a));
        }

        /// GetNearestObjectToLocation 0x00671510: a count of 0 is 1, and the ids are cut to the count (0x006716AB, 0x00671845).
        #[test]
        fn get_nearest_object_to_location_0x00671510_count_is_at_least_one_and_cuts() {
            let (mut w, area) = world();
            for x in [1.0, 2.0, 3.0] {
                creature(&mut w, area, 0, Vec3::new(x, 0.0, 0.0));
            }
            let hero = w.hero();
            for count in [0, 1] {
                // Vector, then Location(area, vector, 0.0), then the command, in one script: the handles live in its stack.
                let ops = vec![
                    Op::Const(I(count)),
                    Op::Const(I(OBJECT_TYPE_CREATURE)),
                    Op::Const(F(0.0)),
                    Op::Const(F(0.0)),
                    Op::Const(F(0.0)),
                    Op::Const(F(0.0)),
                    Op::Action {
                        command: VECTOR,
                        args: 3,
                    },
                    Op::Const(O(area)),
                    Op::Action {
                        command: LOCATION_COMMAND,
                        args: 3,
                    },
                    Op::Action {
                        command: GET_NEAREST_OBJECT_TO_LOCATION,
                        args: 3,
                    },
                    Op::Retn,
                ];
                let mut machine = Machine::default();
                machine.caller = hero;
                machine
                    .run(&Arc::new(Script::assemble("test", ops)), &mut Functions::new(&mut w))
                    .unwrap();
                let got = machine.stack().to_vec();
                assert_eq!(ids(&got).len(), 1, "count {count}");
            }
        }

        /// GetAbilityList 0x00673080: a creature without party data (GetStats 0, 0x00673144) gives an empty list.
        #[test]
        fn get_ability_list_0x00673080_needs_party_data() {
            let (mut w, area) = world();
            let a = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(a).unwrap().abilities.extend([10]);
            let got = call(&mut w, a, GET_ABILITY_LIST, &[O(a), I(0), I(0)]);
            assert!(matches!(got.as_slice(), [Value::Array(_, items)] if items.is_empty()));
        }
    }

    /// `SetPlotActionCooldown` (0x00665B20, command 861): the script name is popped only for more than four arguments
    /// (`00665bbd CMP argc,5`), so a call of four leaves the stack as it found it, where a fifth pop would run it dry.
    #[test]
    fn set_plot_action_cooldown_0x00665b20_pops_its_script_only_for_five() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        assert_eq!(
            crate::test_support::call(&mut w, hero, 861, &[I(1), F(5.0), I(0), O(hero)]),
            []
        );
        assert_eq!(
            crate::test_support::call(
                &mut w,
                hero,
                861,
                &[I(1), F(5.0), I(0), O(hero), Value::String("s".into())]
            ),
            []
        );
    }

    mod script_sweep2 {
        use crate::game::commands::CommandData;
        use crate::game::commands::WAIT;
        use crate::game::commands::queue::queue_player_command;
        use crate::math::Vec3;
        use crate::scripting::commands::{
            ADD_NON_PARTY_FOLLOWER, DELAY_EVENT, EFFECT as EFFECT_COMMAND, EVENT as EVENT_COMMAND, GET_AI_LEVEL,
            GET_ARRAY_SIZE, GET_COMMAND_BY_INDEX, GET_COMMAND_IS_PLAYER_ISSUED, GET_EFFECT_CREATOR, GET_EVENT_LOCATION,
            GET_FACING_FROM_LOCATION, GET_M2DA_FLOAT, GET_M2DA_INT, GET_M2DA_STRING, GET_OBJECT_TYPE, GET_RES_REF,
            REMOVE_NON_PARTY_FOLLOWER, SET_CREATURE_GENDER, SET_GAME_COMPLETION_PERCENTAGE, SPAWN_BODY_BAG,
            SWITCH_WEAPON_SET,
        };
        use crate::scripting::functions::Functions;
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        use crate::test_support::{call, creature, events, world};
        use crate::world::World;
        use crate::world::game::Data;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        fn s(t: &str) -> crate::scripting::value::Value {
            S(Arc::from(t))
        }

        /// A 2DA host that answers only a lookup with no file name.
        struct Unnamed;

        impl Data for Unnamed {
            fn m2da_int(&self, _: i32, _: &str, _: i32, file: &str) -> Option<i32> {
                file.is_empty().then_some(7)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, file: &str) -> Option<f32> {
                file.is_empty().then_some(2.5)
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, file: &str) -> Option<String> {
                file.is_empty().then(|| "x".to_string())
            }
            fn ini_value(&self, _: &str, _: &str) -> Option<String> {
                None
            }
        }

        /// A script command called with fewer arguments than script.ldf declares, over a host that has tables.
        fn call_with_data(
            w: &mut World,
            command: u16,
            args: &[crate::scripting::value::Value],
        ) -> Vec<crate::scripting::value::Value> {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = Functions::new(w);
            f.data = Some(&Unnamed);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        }

        /// `RemoveNonPartyFollower` (0x00631E00, command 352): an id in the list leaves it and has UpdateAILevel run (0x00631E60); an
        /// id not in the list does nothing at all (0x00631E19).
        #[test]
        fn remove_non_party_follower_0x00631e00_acts_only_on_a_listed_id() {
            let (mut w, area) = world();
            let hero = w.hero();
            let listed = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
            let other = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
            assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(listed)]), [I(1)]);
            let before = w.get(other).unwrap().state.clone();
            call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(other)]);
            assert_eq!(w.get(other).unwrap().state, before, "not in the list: no effect");
            assert_eq!(w.party_state.non_party, [listed]);
            call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(listed)]);
            assert!(w.party_state.non_party.is_empty());
        }

        /// `DelayEvent` (0x00657F30, command 128): an object id that is not a live game object queues nothing (0x00657FFA).
        #[test]
        fn delay_event_0x00657f30_drops_an_event_for_no_object() {
            let (mut w, _) = world();
            let hero = w.hero();
            let event = call(&mut w, hero, EVENT_COMMAND, &[I(5)])[0].clone();
            call(
                &mut w,
                hero,
                DELAY_EVENT,
                &[F(0.0), O(OBJECT_INVALID), event.clone(), s("")],
            );
            assert!(events(&mut w).is_empty());
            call(&mut w, hero, DELAY_EVENT, &[F(0.0), O(hero), event, s("")]);
            assert_eq!(events(&mut w).len(), 1);
        }

        /// `Effect` (0x0065C460, command 19): the effect's creator is the caller where it is a game object, else -1 (0x0065C510);
        /// GetEffectCreator is command 612.
        #[test]
        fn effect_0x0065c460_takes_its_creator_from_a_caller_that_exists() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = call(&mut w, hero, EFFECT_COMMAND, &[I(1)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(hero)]);
            let e = call(&mut w, 0x12345, EFFECT_COMMAND, &[I(1)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(OBJECT_INVALID)]);
        }

        /// `GetObjectType` (0x00659470, command 207) and `GetResRef` (0x006594E0, command 208): the party is not found by the object
        /// array, so type 0 and no resref.
        #[test]
        fn get_object_type_0x00659470_does_not_find_the_party() {
            let (mut w, _) = world();
            let hero = w.hero();
            let party = w.party();
            assert_eq!(call(&mut w, hero, GET_OBJECT_TYPE, &[O(party)]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_RES_REF, &[O(party)]), [s("")]);
            assert_ne!(call(&mut w, hero, GET_OBJECT_TYPE, &[O(hero)]), [I(0)]);
        }

        /// `SwitchWeaponSet` (0x0065CCC0, command 273, into `ForScript_SwitchWeaponSet` 0x006A8FA0): a set below the count is switched
        /// to, -1 is the next of the sets, any other number changes nothing (the unsigned test against the set count).
        #[test]
        fn switch_weapon_set_0x0065ccc0_ignores_a_set_out_of_range() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
            let set = |w: &World| w.get(c).unwrap().state.get("weapon_set").copied().unwrap_or(0);
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(2)]);
            assert_eq!(set(&w), 0);
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(-5)]);
            assert_eq!(set(&w), 0);
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(-1)]);
            assert_eq!(set(&w), 1);
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(0)]);
            assert_eq!(set(&w), 0);
        }

        /// `GetArraySize` (0x006608F0, command 708): a value that is not an array has size 0 (ESI zeroed at 0x00660918,
        /// the type chain's JNZ at 0x006609AD skipping `ScriptArray::Size`).
        #[test]
        fn get_array_size_0x006608f0_answers_0_for_a_non_array() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[I(3)]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[F(2.0)]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[s("abc")]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[O(hero)]), [I(0)]);
        }

        /// `GetArraySize` (0x006608F0): an int array (0x40, 0x00660964) answers its element count, `ScriptArray::Size`
        /// (0x00A2DB80, called at 0x006609B7) pushed at 0x006609C5.
        #[test]
        fn get_array_size_0x006608f0_answers_an_int_arrays_count() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = crate::scripting::value::Value::array(0x40, vec![I(5), I(6), I(7)]);
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[a]), [I(3)]);
        }

        /// `GetArraySize` (0x006608F0): every array group the chain 0x00660969 to 0x006609AD lets through answers its count:
        /// float, string, object, resource (0x41 to 0x44) and an engine structure's (0x50 to 0x59).
        #[test]
        fn get_array_size_0x006608f0_answers_every_array_groups_count() {
            let (mut w, _) = world();
            let hero = w.hero();
            let cases = [
                crate::scripting::value::Value::array(0x41, vec![F(1.0), F(2.0)]),
                crate::scripting::value::Value::array(0x42, vec![s("a"), s("b")]),
                crate::scripting::value::Value::array(0x43, vec![O(hero), O(OBJECT_INVALID)]),
                crate::scripting::value::Value::array(
                    0x44,
                    vec![
                        crate::scripting::value::Value::Resource(Arc::from("r")),
                        crate::scripting::value::Value::Resource(Arc::from("q")),
                    ],
                ),
                crate::scripting::value::Value::array(
                    0x53,
                    vec![
                        crate::scripting::value::Value::Engine(crate::scripting::value::Engine { kind: 0x13, id: 1 }),
                        crate::scripting::value::Value::Engine(crate::scripting::value::Engine { kind: 0x13, id: 2 }),
                    ],
                ),
                crate::scripting::value::Value::array(
                    0x59,
                    vec![
                        crate::scripting::value::Value::Engine(crate::scripting::value::Engine { kind: 0x19, id: 1 });
                        2
                    ],
                ),
            ];
            for a in cases {
                assert_eq!(
                    call(&mut w, hero, GET_ARRAY_SIZE, std::slice::from_ref(&a)),
                    [I(2)],
                    "{a:?}"
                );
            }
        }

        /// `GetArraySize` (0x006608F0): an empty array answers 0 (the null vector at 0x006609B3, `Size`'s null begin at
        /// 0x00A2DBD1).
        #[test]
        fn get_array_size_0x006608f0_answers_0_for_an_empty_array() {
            let (mut w, _) = world();
            let hero = w.hero();
            for tag in [0x40, 0x43, 0x50] {
                assert_eq!(
                    call(
                        &mut w,
                        hero,
                        GET_ARRAY_SIZE,
                        &[crate::scripting::value::Value::array(tag, Vec::new())]
                    ),
                    [I(0)]
                );
            }
        }

        /// `GetArraySize` (0x006608F0): an array tagged 0x45 to 0x4F is not let through by the chain at 0x00660964 to
        /// 0x006609AD, so it answers 0. Such an array is reserved by `RSADD` (`Kind::of` takes 0x40 to 0x59) and empty.
        #[test]
        fn get_array_size_0x006608f0_answers_0_for_a_tag_between_the_groups() {
            let (mut w, _) = world();
            let hero = w.hero();
            for tag in [0x45, 0x4A, 0x4F] {
                let a = crate::scripting::value::Kind::of(tag).unwrap().default_value();
                assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[a]), [I(0)]);
            }
        }

        /// `GetArraySize` (0x006608F0): with nothing to pop the command fails (`StackPopValue` at 0x0066092E, -639 at
        /// 0x00660948) and the script stops.
        #[test]
        fn get_array_size_0x006608f0_fails_with_nothing_to_pop() {
            let (mut w, _) = world();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Action {
                        command: GET_ARRAY_SIZE,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
        }

        /// `SetCreatureGender` (0x0065A470, command 264): the stored gender is 1 where the number is not 1 to 3 (0x0065A554).
        #[test]
        fn set_creature_gender_0x0065a470_stores_1_for_a_number_out_of_range() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
            call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(9)]);
            assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&1));
            call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(2)]);
            assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&2));
            call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(0)]);
            assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&1));
        }

        /// `SetGameCompletionPercentage` (0x0073BF80, command 844): a NaN is 0 (0x0073BF8D); the rest is clamped to 0..100.
        #[test]
        fn set_game_completion_percentage_0x0073bf80_takes_nan_as_0() {
            let (mut w, _) = world();
            let hero = w.hero();
            call(&mut w, hero, SET_GAME_COMPLETION_PERCENTAGE, &[F(f32::NAN)]);
            assert_eq!(w.interface.completion, 0.0);
            call(&mut w, hero, SET_GAME_COMPLETION_PERCENTAGE, &[F(150.0)]);
            assert_eq!(w.interface.completion, 100.0);
        }

        /// `GetCommandIsPlayerIssued` (0x00651090, command 628): the command's player flag, which `QueuePlayerCommand` sets (0x0073D060).
        #[test]
        fn get_command_is_player_issued_0x00651090_reads_the_commands_flag() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
            let order = CommandData {
                kind: WAIT,
                ..CommandData::default()
            };
            assert!(queue_player_command(&mut Functions::new(&mut w), c, order, false));
            let current = call(&mut w, hero, GET_COMMAND_BY_INDEX, &[O(c), I(0)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_COMMAND_IS_PLAYER_ISSUED, &[current]), [I(1)]);
        }

        /// `GetAILevel` (0x00659DE0, command 221): -1 where no object is found (0x00659E08).
        #[test]
        fn get_ai_level_0x00659de0_answers_minus_1_for_no_object() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(call(&mut w, hero, GET_AI_LEVEL, &[O(0x12345)]), [I(-1)]);
        }

        /// `GetEventLocation` (0x00658470, command 131): the event's orientation is the empty one, which `GetFacingFromLocation`
        /// (command 463) reads back as -90 (0x00658577).
        #[test]
        fn get_event_location_0x00658470_gives_the_empty_orientation() {
            let (mut w, _) = world();
            let hero = w.hero();
            let event = call(&mut w, hero, EVENT_COMMAND, &[I(5)])[0].clone();
            let location = call(&mut w, hero, GET_EVENT_LOCATION, &[event, I(0)])[0].clone();
            // -pi/2 in the exe's degrees (ToAngle 0x004EE570 by the double at 0x00AF0E50): -90.00008.
            let minus_90 = (f64::from(-std::f32::consts::FRAC_PI_2) * crate::math::angle::DEGREES_PER_RADIAN) as f32;
            assert_eq!(call(&mut w, hero, GET_FACING_FROM_LOCATION, &[location]), [F(minus_90)]);
        }

        /// `GetM2DAInt`, `GetM2DAFloat`, `GetM2DAString` (0x006544F0, 0x006547C0, 0x00653EF0): the file name is popped only for more
        /// than 3 arguments, else it is empty (`CMP argc,3 / JLE`), and the call with the short count runs; SpawnBodyBag's bForce
        /// likewise for more than 1 (0x0065E3D6).
        #[test]
        fn get_m2da_0x006544f0_takes_an_empty_file_name_from_a_short_call() {
            let (mut w, area) = world();
            assert_eq!(call_with_data(&mut w, GET_M2DA_INT, &[I(1), s("A"), I(2)]), [I(7)]);
            assert_eq!(call_with_data(&mut w, GET_M2DA_FLOAT, &[I(1), s("A"), I(2)]), [F(2.5)]);
            assert_eq!(call_with_data(&mut w, GET_M2DA_STRING, &[I(1), s("A"), I(2)]), [s("x")]);
            assert_eq!(
                call_with_data(&mut w, GET_M2DA_INT, &[I(1), s("A"), I(2), s("named")]),
                [I(0)]
            );
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 0.0, 0.0));
            let hero = w.hero();
            assert!(call(&mut w, hero, SPAWN_BODY_BAG, &[O(c)]).is_empty());
        }
    }

    mod script_commands_scr6 {
        use crate::math::Vec3;
        use crate::scripting::commands::{
            ADD_TO_PARTY, DISPLAY_PORTRAIT_MESSAGE, DO_AREA_TRANSITION, EFFECT_AREA_OF_EFFECT, GET_PLOT_GUID,
            SAVE_GAME_POST_CAMPAIGN, SET_DEATH_HINT, SET_LOAD_HINT, SET_OBJECT_ACTIVE, SET_PARTY_LEADER,
        };
        use crate::scripting::functions::Functions;
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::Value;
        use crate::world::World;
        use crate::world::game::Data;
        use crate::world::plots::PlotData;
        use crate::world::state::engine_structures::EngineData;
        use std::sync::Arc;

        fn string(text: &str) -> Value {
            Value::String(Arc::from(text))
        }

        /// A host with one plot and a few hint table rows.
        struct Host;

        impl Data for Host {
            fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
                let (guid, resref) = ("0123456789ABCDEF0123456789ABCDEF", "plt_test");
                (plot.eq_ignore_ascii_case(resref) || plot == guid).then(|| {
                    Arc::new(PlotData {
                        guid: guid.into(),
                        resref: resref.into(),
                        ..PlotData::default()
                    })
                })
            }

            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }

            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }

            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }

            /// SetDeathHint's and SetLoadHint's StrRef cell, read by its column's hash (0x00660E82, 0x00660FA2).
            fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
                let strref = column_hash == crate::gui::functions::STRREF_HASH as i32;
                (strref && matches!((table, row), (205, 7) | (272, 2) | (206, 3) | (206, 5))).then_some(1000 + row)
            }
        }

        fn call_with_host(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = Functions::new(w);
            f.data = Some(&Host);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        }

        /// ScriptCommand::DOAREATRANSITION 0x0065F5F0: the module's areas are asked (0x0065F6F9, `ForScript_DoAreaTransition`); an
        /// area the module has is requested with the calling object's id kept (0x0065F6E2, ArrivalPoint+0x7C), the answer 1; any other
        /// tag answers 0 and requests nothing.
        #[test]
        fn do_area_transition_0x0065f5f0_asks_the_module_and_keeps_the_caller() {
            let (mut w, _) = crate::test_support::world();
            let hero = w.hero();
            let stack =
                crate::test_support::call(&mut w, hero, DO_AREA_TRANSITION, &[string("nowhere"), string("start")]);
            assert_eq!(stack, [Value::Int(0)]);
            assert!(w.area_transition.is_none());
            let stack = crate::test_support::call(&mut w, hero, DO_AREA_TRANSITION, &[string("A"), string("start")]);
            assert_eq!(stack, [Value::Int(1)]);
            assert_eq!(w.area_transition, Some(("A".into(), "start".into())));
            assert_eq!(w.area_transition_caller, hero);
        }

        /// ScriptCommand::GETPLOTGUID 0x0065FE60: the plot is found by its resref alone, in the case given (0x0065FEFF,
        /// `ForScript_GetPlotGUID` 0x0075CB30); a GUID or another case answers "".
        #[test]
        fn get_plot_guid_0x0065fe60_matches_the_resref_exactly() {
            let (mut w, _) = crate::test_support::world();
            let guid = "0123456789ABCDEF0123456789ABCDEF";
            assert_eq!(
                call_with_host(&mut w, GET_PLOT_GUID, &[string("plt_test")]),
                [string(guid)]
            );
            assert_eq!(
                call_with_host(&mut w, GET_PLOT_GUID, &[string("PLT_TEST")]),
                [string("")]
            );
            assert_eq!(call_with_host(&mut w, GET_PLOT_GUID, &[string(guid)]), [string("")]);
        }

        /// ScriptCommand::SETDEATHHINT 0x00660DC0: the row is looked up at the call, the table 205 where one argument is given
        /// (0x00660E25); a row not found sets no hint and leaves the earlier one.
        #[test]
        fn set_death_hint_0x00660dc0_resolves_at_the_call_and_keeps_the_last_found() {
            let (mut w, _) = crate::test_support::world();
            call_with_host(&mut w, SET_DEATH_HINT, &[Value::Int(7)]);
            assert_eq!(w.interface.death_hint, Some(1007));
            call_with_host(&mut w, SET_DEATH_HINT, &[Value::Int(2), Value::Int(272)]);
            assert_eq!(w.interface.death_hint, Some(1002));
            call_with_host(&mut w, SET_DEATH_HINT, &[Value::Int(99), Value::Int(272)]);
            assert_eq!(w.interface.death_hint, Some(1002));
        }

        /// ScriptBackend::ForScript_SetLoadHint 0x00652730: a found row's hint replaces the earlier one whole (the id, the
        /// string and the flags are all copied over the attribute, 0x00652746-0x0065276D): the last hint set is the one kept.
        #[test]
        fn for_script_set_load_hint_0x00652730_replaces_the_earlier_hint() {
            let (mut w, _) = crate::test_support::world();
            call_with_host(&mut w, SET_LOAD_HINT, &[Value::Int(3), Value::Int(206)]);
            assert_eq!(w.interface.load_hint, Some(1003));
            call_with_host(&mut w, SET_LOAD_HINT, &[Value::Int(5), Value::Int(206)]);
            assert_eq!(w.interface.load_hint, Some(1005));
            call_with_host(&mut w, SET_LOAD_HINT, &[Value::Int(3), Value::Int(206)]);
            assert_eq!(w.interface.load_hint, Some(1003));
        }

        /// ScriptBackend::ForScript_SetLoadHint 0x00652730: the hint lives on in the Loading scene's attribute (+0xC0) after the
        /// call; nothing but another SetLoadHint changes it, not the death hint's own command beside it.
        #[test]
        fn for_script_set_load_hint_0x00652730_keeps_the_hint_after_the_call() {
            let (mut w, _) = crate::test_support::world();
            call_with_host(&mut w, SET_LOAD_HINT, &[Value::Int(5), Value::Int(206)]);
            call_with_host(&mut w, SET_DEATH_HINT, &[Value::Int(7)]);
            assert_eq!(w.interface.load_hint, Some(1005));
            assert_eq!(w.interface.death_hint, Some(1007));
        }

        /// ScriptCommand::SAVEGAMEPOSTCAMPAIGN 0x00660BE0: pops nothing and sends the save proxy a SaveGameMessage of kind 3, which
        /// the host takes once.
        #[test]
        fn save_game_post_campaign_0x00660be0_asks_the_host_for_the_kind_3_save_once() {
            let (mut w, _) = crate::test_support::world();
            let hero = w.hero();
            assert!(crate::test_support::call(&mut w, hero, SAVE_GAME_POST_CAMPAIGN, &[]).is_empty());
            assert!(crate::gui::interface_queues::take_post_campaign_save(&mut w));
            assert!(!crate::gui::interface_queues::take_post_campaign_save(&mut w));
        }

        /// ScriptCommand::DISPLAYPORTRAITMESSAGE 0x00661F40: an InvokeCallbackMessage for the Portraits movie, its argument
        /// "<object id> <colour> <text>" (0x00662050).
        #[test]
        fn display_portrait_message_0x00661f40_calls_the_portraits_movie() {
            let (mut w, _) = crate::test_support::world();
            let hero = w.hero();
            crate::test_support::call(
                &mut w,
                hero,
                DISPLAY_PORTRAIT_MESSAGE,
                &[Value::Object(hero), string("Hello"), Value::Int(5)],
            );
            let call = &w.interface.movie_calls[0];
            assert_eq!(
                (call.movie.as_str(), call.object.as_str(), call.method.as_str()),
                ("portraits", "SharedLibrary.Portrait", "DisplayPortraitMessage")
            );
            assert_eq!(call.argument, Some(format!("{hero} 5 Hello")));
        }

        /// ScriptCommand::SETACTIVE 0x006618B0: deactivating an active creature with an animation queues a PlayAnimation command and
        /// marks the deactivation pending and the creature non-interactive (0x00661AA8); it is inactive only when that command ends.
        /// A plain deactivation goes at once.
        #[test]
        fn set_active_0x006618b0_queues_the_animated_deactivation() {
            let (mut w, area) = crate::test_support::world();
            let hero = w.hero();
            let c = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
            w.get_mut(c).unwrap().active = true;
            crate::test_support::call(
                &mut w,
                hero,
                SET_OBJECT_ACTIVE,
                &[Value::Object(c), Value::Int(0), Value::Int(5), Value::Int(0)],
            );
            let o = w.get(c).unwrap();
            assert!(o.deactivating && o.active);
            assert_eq!(o.state.get("interactive"), Some(&0));
            assert_eq!(
                o.commands.front().map(|x| x.kind),
                Some(crate::game::commands::PLAY_ANIMATION)
            );
            assert!(!o.is_active());
            let d = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
            w.get_mut(d).unwrap().active = true;
            crate::test_support::call(
                &mut w,
                hero,
                SET_OBJECT_ACTIVE,
                &[Value::Object(d), Value::Int(0), Value::Int(0), Value::Int(0)],
            );
            assert!(!w.get(d).unwrap().active);
        }

        /// ScriptCommand::EFFECTAREAOFEFFECT 0x00662610: the script's name is lower-cased before its ".ncs" is cut (0x0066271C); the
        /// third argument is popped for more than two arguments alone (0x006626CC); the creator is the caller where it is an object
        /// (0x006627B9).
        #[test]
        fn effect_area_of_effect_0x00662610_lowercases_the_script_and_takes_two_arguments() {
            let (mut w, _) = crate::test_support::world();
            let hero = w.hero();
            let stack = crate::test_support::call(
                &mut w,
                hero,
                EFFECT_AREA_OF_EFFECT,
                &[Value::Int(3), Value::Resource("My_Script.NCS".into())],
            );
            let Some(Value::Engine(e)) = stack.first() else {
                panic!("{stack:?}")
            };
            let Some(EngineData::Effect(effect)) = w.engine(e.id) else {
                panic!("no effect")
            };
            assert_eq!(effect.strings, ["my_script"]);
            assert_eq!(effect.creator, hero);
        }

        /// ScriptCommand::SETPARTYLEADER 0x00661320: the leader is moved to the head of the active party's stored list at the call
        /// (ForScript_SetPartyLeader 0x00636180, 0x00636216), where it is in it and not first; the order then stays, as it was left
        /// (the talk table's gender, 0x0066135A, follows the new leader).
        #[test]
        fn set_party_leader_0x00661320_reorders_the_active_party_once() {
            let (mut w, area) = crate::test_support::world();
            let hero = w.hero();
            let a = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
            let b = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
            for c in [a, b] {
                crate::test_support::call(&mut w, hero, ADD_TO_PARTY, &[Value::Object(c), Value::Object(hero)]);
            }
            assert_eq!(crate::game::party::membership::members_in_order(&w), [hero, a, b]);
            crate::test_support::call(&mut w, hero, SET_PARTY_LEADER, &[Value::Object(a)]);
            crate::test_support::call(&mut w, hero, SET_PARTY_LEADER, &[Value::Object(b)]);
            // A stays where B's move left it, second: the order is stored, not rebuilt from the leader.
            assert_eq!(crate::game::party::membership::members_in_order(&w), [b, a, hero]);
        }
    }

    /// `GetEventObject` (0x00650990, command 117): an index past the list gives what CDataArrays::GetObject answers for it,
    /// 0xFFFFFFFF (`GetObject` 0x00A5A2B0 returns it), pushed as it is (0x006509DB): OBJECT_INVALID.
    #[test]
    fn get_event_object_0x00650990_past_the_list_gives_minus_one() {
        use crate::scripting::commands::{EVENT as EVENT_COMMAND, GET_EVENT_OBJECT};
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
        };
        use crate::test_support::{creature, world};
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let ops = vec![
            Op::Const(I(0)),
            Op::Const(I(1)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = me;
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        assert_eq!(machine.stack(), [O(crate::scripting::value::OBJECT_INVALID)]);
    }

    /// `ScriptCommand::GETEVENTOBJECT` (0x00650990): the event popped, then the index, and the object
    /// `CDataArrays::GetObject` (0x00A5A2B0) answers for it pushed as it is.
    mod get_event_object_0x00650990 {
        use crate::math::Vec3;
        use crate::scripting::commands::GET_EVENT_OBJECT;
        use crate::scripting::events::EventData;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::{
            scripting::{
                functions::Functions,
                machine::{Machine, Op, Script},
                value::OBJECT_INVALID,
            },
            world::World,
        };
        use std::sync::Arc;

        /// An event of kind 5 holding these objects, kept by the world, and its handle.
        fn event_with(w: &mut World, objects: &[u32]) -> (u64, Value) {
            let mut e = EventData::new(5);
            e.objects = objects.to_vec();
            let id = w.keep(EngineData::Event(e));
            (id, Value::Engine(Engine { kind: super::EVENT, id }))
        }

        /// The command run with these cells, the first on top, as a failing call leaves its answer.
        fn run(w: &mut World, caller: u32, cells: &[Value]) -> Result<Vec<Value>, String> {
            let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = caller;
            machine
                .run(&script, &mut Functions::new(w))
                .map_err(|e| format!("{e:?}"))?;
            Ok(machine.stack().to_vec())
        }

        /// An index inside the list gives the id stored there (0x00A5A2CF, pushed at 0x006509DB).
        #[test]
        fn gives_the_object_at_the_index() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[me, 7, 9]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(0)]), [O(me)]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(1)]), [O(7)]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(2)]), [O(9)]);
        }

        /// An index at or past the end gives 0xFFFFFFFF (`JNC` at 0x00A5A2CC to `OR EAX,-1` at 0x00A5A2D9): OBJECT_INVALID.
        #[test]
        fn past_the_end_gives_object_invalid() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[me, 7]);
            assert_eq!(
                call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(2)]),
                [O(OBJECT_INVALID)]
            );
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(100)]), [O(OBJECT_INVALID)]);
        }

        /// The index is compared unsigned (JNC at 0x00A5A2CC): a negative one is past the end.
        #[test]
        fn a_negative_index_gives_object_invalid() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[me, 7]);
            assert_eq!(
                call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(-1)]),
                [O(OBJECT_INVALID)]
            );
            assert_eq!(
                call(&mut w, me, GET_EVENT_OBJECT, &[e, I(i32::MIN)]),
                [O(OBJECT_INVALID)]
            );
        }

        /// An event with no object list (`JZ` at 0x00A5A2B5 and 0x00A5A2BC) gives OBJECT_INVALID at index 0 too.
        #[test]
        fn an_event_with_no_objects_gives_object_invalid() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[]);
            assert_eq!(
                call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(0)]),
                [O(OBJECT_INVALID)]
            );
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(1)]), [O(OBJECT_INVALID)]);
        }

        /// The stored id is not looked up: one that names no object, and 0, come back as stored.
        #[test]
        fn the_id_is_pushed_unchecked() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let stray = 0x1234_5678;
            assert!(w.get(stray).is_none());
            let (_, e) = event_with(&mut w, &[stray, 0]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(0)]), [O(stray)]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(1)]), [O(0)]);
        }

        /// The event is popped first (0x0065099F), then the index (0x006509BE): a cell of the wrong type in either place
        /// fails the command (-639, 0x006509A8).
        #[test]
        fn a_failed_pop_fails_the_command() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[me]);
            assert_eq!(run(&mut w, me, &[e.clone(), I(0)]), Ok(vec![O(me)]));
            assert!(run(&mut w, me, &[I(0), e.clone()]).is_err());
            assert!(run(&mut w, me, &[I(0), I(0)]).is_err());
            assert!(run(&mut w, me, &[e, F(0.0)]).is_err());
        }

        /// The event is only read (GetObject reads, the handler frees its own copy at 0x006509FC): the script's event keeps
        /// its objects and can be read again.
        #[test]
        fn the_event_is_left_as_it_was() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (id, e) = event_with(&mut w, &[me, 7]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(1)]), [O(7)]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(1)]), [O(7)]);
            let Some(EngineData::Event(kept)) = w.engine(id) else {
                panic!("the event is gone")
            };
            assert_eq!(kept.objects, [me, 7]);
            assert_eq!(kept.kind, 5);
        }
    }

    /// `ScriptCommand::GETEVENTSTRING` (0x00650AB0): the event popped, then the index, and a copy of the string
    /// `CDataArrays::GetString` (0x00A5A2E0) answers for it pushed.
    mod get_event_string_0x00650ab0 {
        use crate::math::Vec3;
        use crate::scripting::commands::{GET_EVENT_STRING, SET_EVENT_STRING};
        use crate::scripting::events::EventData;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Float as F, Int as I};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::{
            scripting::{
                functions::Functions,
                machine::{Machine, Op, Script},
            },
            world::World,
        };
        use std::sync::Arc;

        fn s(t: &str) -> Value {
            Value::String(Arc::from(t))
        }

        /// An event of kind 5 holding these strings, kept by the world, and its handle.
        fn event_with(w: &mut World, strings: &[&str]) -> (u64, Value) {
            let mut e = EventData::new(5);
            e.strings = strings.iter().map(|t| t.to_string()).collect();
            let id = w.keep(EngineData::Event(e));
            (id, Value::Engine(Engine { kind: super::EVENT, id }))
        }

        /// The command run with these cells, the first on top, as a failing call leaves its answer.
        fn run(w: &mut World, caller: u32, cells: &[Value]) -> Result<Vec<Value>, String> {
            let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: GET_EVENT_STRING,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = caller;
            machine
                .run(&script, &mut Functions::new(w))
                .map_err(|e| format!("{e:?}"))?;
            Ok(machine.stack().to_vec())
        }

        /// The event is popped (0x00650AFC), then the index (0x00650B28), and one string pushed (0x00650B54): a cell
        /// under the two arguments stays, the answer on top of it.
        #[test]
        fn pops_the_event_then_the_index_and_pushes_one_string() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["a", "b"]);
            assert_eq!(run(&mut w, me, &[e, I(1), I(77)]), Ok(vec![I(77), s("b")]));
        }

        /// An index inside the list gives the string kept there (the CALL at 0x00650B3A, copied at 0x00650B44).
        #[test]
        fn gives_the_string_at_the_index() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["first", "", "third"]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e.clone(), I(0)]), [s("first")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e.clone(), I(1)]), [s("")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e, I(2)]), [s("third")]);
        }

        /// An index outside the list (past the end, negative, or an event with no strings) gives GetString's static
        /// empty string (`s_emptyString` 0x00C4C12C).
        #[test]
        fn outside_the_list_gives_the_empty_string() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["a", "b"]);
            for index in [2, 100, -1, i32::MIN] {
                assert_eq!(
                    call(&mut w, me, GET_EVENT_STRING, &[e.clone(), I(index)]),
                    [s("")],
                    "{index}"
                );
            }
            let (_, none) = event_with(&mut w, &[]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[none.clone(), I(0)]), [s("")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[none, I(1)]), [s("")]);
        }

        /// SetEventString(-1) writes its string to the shared s_default (0x00C1D23C), not to GetString's own
        /// s_emptyString (0x00C4C12C): a read outside the list is still empty afterwards.
        #[test]
        fn outside_the_list_stays_empty_after_set_event_string_minus_one() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["a"]);
            let set = call(&mut w, me, SET_EVENT_STRING, &[e.clone(), I(-1), s("spoil")]).remove(0);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[set, I(0)]), [s("")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e, I(5)]), [s("")]);
        }

        /// A cell of the wrong type in the event's place (0xFFFFFD81 at 0x00650B16) or the index's (`JZ` at 0x00650B2F to
        /// the same exit) fails the command.
        #[test]
        fn a_failed_pop_fails_the_command() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["a"]);
            assert_eq!(run(&mut w, me, &[e.clone(), I(0)]), Ok(vec![s("a")]));
            assert!(run(&mut w, me, &[I(0), e.clone()]).is_err());
            assert!(run(&mut w, me, &[I(0), I(0)]).is_err());
            assert!(run(&mut w, me, &[e, F(0.0)]).is_err());
        }

        /// The event is only read (the handler frees its own copy at 0x00650B83): the script's event keeps its strings
        /// and can be read again.
        #[test]
        fn the_event_is_left_as_it_was() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (id, e) = event_with(&mut w, &["a", "b"]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e.clone(), I(1)]), [s("b")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e, I(1)]), [s("b")]);
            let Some(EngineData::Event(kept)) = w.engine(id) else {
                panic!("the event is gone")
            };
            assert_eq!(kept.strings, ["a", "b"]);
            assert_eq!(kept.kind, 5);
        }
    }

    /// GetLocalString(object, name) as a script calls it: the one value it pushes.
    fn get_local_string(w: &mut World, object: u32, name: &str) -> Value {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(name),
                Op::Const(O(object)),
                Op::Action {
                    command: GET_LOCAL_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(w)).unwrap();
        match machine.stack() {
            [v] => v.clone(),
            stack => panic!("GetLocalString left {stack:?}"),
        }
    }

    /// SetLocalString(object, name, value) as a script calls it.
    fn set_local_string(w: &mut World, object: u32, name: &str, value: &str) {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(value),
                s(name),
                Op::Const(O(object)),
                Op::Action {
                    command: SET_LOCAL_STRING,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        Machine::default().run(&script, &mut Functions::new(w)).unwrap();
    }

    fn text_value(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// `ForScript_GetLocalString` (0x00702EF0): a string variable found gives its string as stored (the copy of its +0xC at
    /// 0x00702F5C), spaces and case kept.
    #[test]
    fn for_script_get_local_string_0x00702ef0_gives_the_variables_string() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        set_local_string(&mut w, c, "GREETING", " Hello, Warden ");
        assert_eq!(get_local_string(&mut w, c, "GREETING"), text_value(" Hello, Warden "));
        w.get_mut(c)
            .unwrap()
            .locals
            .strings
            .insert("PLAIN".to_string(), "x".to_string());
        assert_eq!(get_local_string(&mut w, c, "PLAIN"), text_value("x"));
    }

    /// 0x00702F54 `JZ` to 0x00702F63: no string variable under the name gives the empty string (g_emptyString 0x00C2BE00).
    #[test]
    fn for_script_get_local_string_0x00702ef0_gives_the_empty_string_for_a_missing_name() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        set_local_string(&mut w, c, "GREETING", "hello");
        assert_eq!(get_local_string(&mut w, c, "FAREWELL"), text_value(""));
        assert_eq!(get_local_string(&mut w, c, ""), text_value(""));
    }

    /// `FindVariable`'s type 3 (`PUSH 0x3` at 0x00702F40) walks the string variables' array (this + 3 × 0x10) alone: with an
    /// int, a float and an object of the name but no string, the empty string is copied (0x00702F6F).
    #[test]
    fn for_script_get_local_string_0x00702ef0_reads_the_string_table_alone() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let l = &mut w.get_mut(c).unwrap().locals;
        l.ints.insert("SHARED".to_string(), 7);
        l.floats.insert("SHARED".to_string(), 2.5);
        l.objects.insert("SHARED".to_string(), c);
        assert_eq!(get_local_string(&mut w, c, "SHARED"), text_value(""));
        set_local_string(&mut w, c, "SHARED", "s");
        assert_eq!(get_local_string(&mut w, c, "SHARED"), text_value("s"));
        assert_eq!(w.get(c).unwrap().locals.ints.get("SHARED"), Some(&7));
    }

    /// `CCPlaceable::HasLosMask` (0x0074D250) reads the door's PLC_AT_DEST_AREA_TAG through 0x00702EF0: set by SetLocalString
    /// to an area's tag, the door is a transition; never set, or set empty (the empty string either way), it is not.
    #[test]
    fn for_script_get_local_string_0x00702ef0_is_what_has_los_mask_reads() {
        let mut w = World::default();
        let door = w.add(ObjectType::Placeable, "d", "d", w.module(), Vec3::ZERO);
        w.get_mut(door)
            .unwrap()
            .state
            .insert("base_type", crate::game::combat::attack::SIGHT_BLOCKING_DOOR);
        assert!(
            !crate::game::combat::attack::has_los_mask(w.get(door).unwrap()),
            "no local: the empty string"
        );
        set_local_string(&mut w, door, crate::game::combat::attack::PLC_AT_DEST_AREA_TAG, "");
        assert!(
            !crate::game::combat::attack::has_los_mask(w.get(door).unwrap()),
            "set empty"
        );
        set_local_string(
            &mut w,
            door,
            crate::game::combat::attack::PLC_AT_DEST_AREA_TAG,
            "den01al",
        );
        assert_eq!(
            get_local_string(&mut w, door, crate::game::combat::attack::PLC_AT_DEST_AREA_TAG),
            text_value("den01al")
        );
        assert!(crate::game::combat::attack::has_los_mask(w.get(door).unwrap()));
    }

    /// `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60, CALL EDX at 0x0064DD81): a command with a handler runs it, and
    /// what the handler pushed is the script's to go on with.
    #[test]
    fn execute_command_0x0064dd60_runs_the_handler() {
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(Value::String(Arc::from("abcd")));
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::GET_STRING_LENGTH,
            1,
        )
        .unwrap();
        assert_eq!(machine.stack(), [I(4)]);
    }

    /// ExecuteCommand hands the handler the call's argument count (0x0064DD79-0x0064DD7D): PrintToLogWindow (0x0064E370)
    /// pops its prefix only for 2 arguments or more, so with 1 the cell under the text stays.
    #[test]
    fn execute_command_0x0064dd60_passes_the_argument_count() {
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(Value::String(Arc::from("prefix")));
        machine.push(Value::String(Arc::from("text")));
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::PRINT_TO_LOG_WINDOW,
            1,
        )
        .unwrap();
        assert_eq!(machine.stack(), [Value::String(Arc::from("prefix"))]);
        machine.push(Value::String(Arc::from("text")));
        Host::call(
            &mut Functions::new(&mut world),
            &mut machine,
            crate::scripting::commands::PRINT_TO_LOG_WINDOW,
            2,
        )
        .unwrap();
        assert!(machine.stack().is_empty());
    }

    /// PrintToLog run on `stack` (the last cell on top) with one argument: its answer, the stack it leaves and its log.
    fn print_to_log(stack: &[Value]) -> (Result<(), String>, Vec<Value>, Vec<String>) {
        let mut world = World::default();
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v.clone());
        }
        let mut f = Functions::new(&mut world);
        let answer = Host::call(&mut f, &mut machine, crate::scripting::commands::PRINT_TO_LOG, 1);
        (answer, machine.stack().to_vec(), f.log)
    }

    /// `ScriptCommand::PRINTTOLOG` (0x00668820): with a string on top, that one cell is popped (`StackPopCells(1)` at
    /// 0x0066888B) and nothing is pushed (0x00668890); the cell beneath stays.
    #[test]
    fn print_to_log_0x00668820_pops_one_cell_and_pushes_nothing() {
        let (answer, stack, _) = print_to_log(&[I(7), Value::String(Arc::from("hello"))]);
        assert!(answer.is_ok());
        assert_eq!(stack, [I(7)]);
    }

    /// 0x00668869, 0x0066887B: the string is written once, as given, on the Script channel ([`SCRIPT_LOG_CHANNEL`]).
    #[test]
    fn print_to_log_0x00668820_writes_the_string_on_the_script_channel() {
        use crate::world::game::SCRIPT_LOG_CHANNEL;
        let (_, _, log) = print_to_log(&[Value::String(Arc::from("hello"))]);
        assert_eq!(log, [format!("[{SCRIPT_LOG_CHANNEL}] hello")]);
    }

    /// 0x0066882E-0x00668837: a top cell that is no string fails the command (-639) before anything is written, the stack
    /// as it was.
    #[test]
    fn print_to_log_0x00668820_fails_without_a_string_and_writes_nothing() {
        let (answer, stack, log) = print_to_log(&[I(7), I(3)]);
        assert!(answer.is_err());
        assert_eq!(stack, [I(7), I(3)]);
        assert!(log.is_empty(), "{log:?}");
        // 0x00A2D1F3: no cell at depth 0 is the same failure.
        let (answer, stack, log) = print_to_log(&[]);
        assert!(answer.is_err());
        assert!(stack.is_empty());
        assert!(log.is_empty(), "{log:?}");
    }

    /// PrintToLog writes on the Script channel; PrintToLogAndFlush (0x0064E250) is another command, whose line is not
    /// PrintToLog's.
    #[test]
    fn print_to_log_0x00668820_is_not_print_to_log_and_flush() {
        use crate::world::game::SCRIPT_LOG_CHANNEL;
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(Value::String(Arc::from("hello")));
        let mut f = Functions::new(&mut world);
        Host::call(
            &mut f,
            &mut machine,
            crate::scripting::commands::PRINT_TO_LOG_AND_FLUSH,
            1,
        )
        .unwrap();
        assert!(machine.stack().is_empty());
        assert_ne!(f.log, [format!("[{SCRIPT_LOG_CHANNEL}] hello")]);
    }

    /// ExecuteCommand (0x0064DD6F-0x0064DD87): a number whose handler slot is empty (649, 650, 729) answers -642 before
    /// anything is popped, and a script that calls one fails.
    #[test]
    fn execute_command_0x0064dd60_empty_slot_answers_642_unpopped() {
        use crate::scripting::commands::{GET_MAP_PATCH_STATE, SET_DEAD, SET_MAP_PATCH_STATE};
        let mut world = World::default();
        for (command, args) in [(SET_MAP_PATCH_STATE, 2), (GET_MAP_PATCH_STATE, 1), (SET_DEAD, 2)] {
            let mut machine = Machine::default();
            machine.push(I(1));
            machine.push(O(crate::scripting::value::OBJECT_INVALID));
            let error = Host::call(&mut Functions::new(&mut world), &mut machine, command, args).unwrap_err();
            assert!(error.contains("-642"), "{command}: {error}");
            assert_eq!(
                machine.stack(),
                [I(1), O(crate::scripting::value::OBJECT_INVALID)],
                "{command}"
            );
        }
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(I(1)),
                Op::Const(O(crate::scripting::value::OBJECT_INVALID)),
                Op::Action {
                    command: SET_DEAD,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let error = Machine::default()
            .run(&script, &mut Functions::new(&mut world))
            .unwrap_err();
        assert!(error.what.contains("-642"), "{error}");
    }
}

/// Script commands as a script runs them, through the machine and the host's `Data`: the ini reader, the locals, the log
/// and the maths and string commands.
#[cfg(test)]
mod script_command_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::{
        ANGLE_TO_VECTOR, FEET_TO_METERS, FLOAT_TO_INT, GET_AUTO_LEVEL_UP, GET_COMMAND_TYPE, GET_FACING_FROM_LOCATION,
        GET_LOCAL_COMMAND, GET_LOCAL_LOCATION, GET_LOCAL_OBJECT, INT_TO_FLOAT, INT_TO_STRING, POW, PRINT_TO_LOG_WINDOW,
        PROBE, RANDOM, READ_INI_ENTRY, SEND_GAME_EVENT_RUN_DATABASE, SET_AUTO_LEVEL_UP, SET_LOCAL_FLOAT,
        SET_LOCAL_OBJECT, SET_LOCAL_PLAYER, SET_LOCAL_STRING, STRING_TO_FLOAT, STRING_TO_INT, VECTOR_TO_STRING,
        YARDS_TO_METERS,
    };
    use crate::{
        scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::{OBJECT_INVALID, Value},
        },
        world::{World, game::Data},
    };
    use std::sync::Arc;
    // The event commands' tests (GetEventInteger 0x00650740, SetEventInteger 0x006507C0, GetEventFloat 0x00650860).
    use super::EVENT;
    use crate::scripting::commands::{GET_EVENT_FLOAT, GET_EVENT_INTEGER, SET_EVENT_INTEGER};
    use crate::scripting::events::EventData;
    use crate::scripting::value::Engine;
    use crate::scripting::value::Value::{Float as F, Int as I};
    use crate::world::state::engine_structures::EngineData;

    /// A host whose DragonAge.ini holds a few entries of every kind ReadIniEntry meets.
    struct Ini;

    impl Data for Ini {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ini_value(&self, section: &str, key: &str) -> Option<String> {
            match (section, key) {
                ("GameOptions", "Locale") => Some("en".into()),
                ("GameOptions", "Edge254") => Some("x".repeat(254)),
                ("GameOptions", "Edge255") => Some("x".repeat(255)),
                ("GameOptions", "Edge253") => Some("x".repeat(253)),
                ("GameOptions", "Unset") => Some("(UNASSIGNED)".into()),
                ("OnlineOptions", _) => Some("secret".into()),
                _ => None,
            }
        }
    }

    fn text(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// Runs script command 809 (ReadIniEntry) over each (heading, label) and returns the answers.
    fn read_ini_entry(entries: &[(&str, &str)]) -> Vec<Value> {
        let mut world = World::default();
        let mut ops = Vec::new();
        for (heading, label) in entries {
            ops.extend([
                Op::Const(text(label)),
                Op::Const(text(heading)),
                Op::Action {
                    command: READ_INI_ENTRY,
                    args: 2,
                },
            ]);
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        functions.data = Some(&Ini);
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    }

    /// `ReadIniEntry` (script command 809, 0x00674E90): the "OnlineOptions" heading answers "Access Denied" whatever the file
    /// holds (0x00674FAB); a value of 0xFE or 0xFF units (0x004E1C66, 0x004E1C6E) or "(UNASSIGNED)" (0x004E1C8B) answers "";
    /// any other entry, a missing one excepted (also ""), answers the file's value.
    #[test]
    fn read_ini_entry_0x00674e90_hides_online_options_and_blanks_unusable_values() {
        assert_eq!(
            read_ini_entry(&[
                ("OnlineOptions", "Anything"),
                ("GameOptions", "Edge254"),
                ("GameOptions", "Edge255"),
                ("GameOptions", "Unset"),
                ("GameOptions", "Edge253"),
                ("GameOptions", "Locale"),
                ("GameOptions", "Missing"),
            ]),
            [
                text("Access Denied"),
                text(""),
                text(""),
                text(""),
                text(&"x".repeat(253)),
                text("en"),
                text(""),
            ]
        );
    }

    /// A host that says every object's locals are declared before a script runs (as the exe's template loader does).
    struct Declared;

    impl Data for Declared {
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

    /// `ForScript_SetLocalFloat` (0x00703DF0) and `ForScript_SetLocalString` (0x00703E30) ask for no creation (create 0, 0x00703E03,
    /// 0x00703E46): a name the object's table declares takes the value, an undeclared name is left alone.
    #[test]
    fn set_local_0x00703df0_and_0x00703e30_store_only_a_declared_name() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .floats
            .insert("DECLARED".into(), 0.0);
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .strings
            .insert("DECLARED".into(), String::new());
        let o = |h| Value::Object(h);
        let ops = vec![
            Op::Const(Value::Float(2.5)),
            Op::Const(text("DECLARED")),
            Op::Const(o(hero)),
            Op::Action {
                command: SET_LOCAL_FLOAT,
                args: 3,
            },
            Op::Const(Value::Float(2.5)),
            Op::Const(text("UNDECLARED")),
            Op::Const(o(hero)),
            Op::Action {
                command: SET_LOCAL_FLOAT,
                args: 3,
            },
            Op::Const(text("x")),
            Op::Const(text("DECLARED")),
            Op::Const(o(hero)),
            Op::Action {
                command: SET_LOCAL_STRING,
                args: 3,
            },
            Op::Const(text("x")),
            Op::Const(text("UNDECLARED")),
            Op::Const(o(hero)),
            Op::Action {
                command: SET_LOCAL_STRING,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        let mut functions = Functions::new(&mut world);
        functions.data = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
        let locals = &world.get(hero).unwrap().locals;
        assert_eq!(locals.floats.get("DECLARED"), Some(&2.5));
        assert_eq!(locals.strings.get("DECLARED").map(String::as_str), Some("x"));
        assert!(!locals.floats.contains_key("UNDECLARED"));
        assert!(!locals.strings.contains_key("UNDECLARED"));
    }

    /// SetLocalFloat (SETLOCALFLOAT 0x00656420 into ForScript_SetLocalFloat 0x00703DF0, create 0 and flag 1) run by a
    /// script on the hero, with the locals declared first.
    fn set_local_float(world: &mut World, name: &str, value: f32) {
        let hero = world.hero();
        let ops = vec![
            Op::Const(Value::Float(value)),
            Op::Const(text(name)),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_LOCAL_FLOAT,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        let mut functions = Functions::new(world);
        functions.data = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
    }

    /// ForScript_SetLocalFloat (0x00703DF0): a float set on a name the float table holds replaces its value
    /// (`MOV [EAX+0xC], ECX` at 0x00703E0E).
    #[test]
    fn for_script_set_local_float_0x00703df0_replaces_a_held_value() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.floats.declare("F".into(), 1.0);
        set_local_float(&mut world, "F", 4.5);
        assert_eq!(world.get(hero).unwrap().locals.floats.get("F"), Some(&4.5));
    }

    /// ForScript_SetLocalFloat (0x00703DF0) with create 0 (`PUSH 0x0` at 0x0065654B): a name the float table lacks is
    /// not made and nothing is written (`JZ` at 0x00703E03).
    #[test]
    fn for_script_set_local_float_0x00703df0_makes_nothing_with_create_0() {
        let mut world = World::default();
        let hero = world.hero();
        set_local_float(&mut world, "MISSING", 4.5);
        let floats = &world.get(hero).unwrap().locals.floats;
        assert!(!floats.contains_key("MISSING"));
        assert!(!floats.is_changed("MISSING"));
    }

    /// ForScript_SetLocalFloat (0x00703DF0) with create 1, as the VarTable reader (0x00704240) calls it: a name the float
    /// table lacks is made and takes the value.
    #[test]
    fn for_script_set_local_float_0x00703df0_makes_a_missing_name_with_create_1() {
        let mut locals = crate::world::state::script_variables::Locals::default();
        locals.floats.set_local("NEW".into(), 2.5, false);
        assert_eq!(locals.floats.get("NEW"), Some(&2.5));
    }

    /// ForScript_SetLocalFloat (0x00703DF0) looks in the float table alone (`PUSH 0x2` at 0x00703DF9): a name declared
    /// only as an int is missing for the float set, which writes nothing, the int untouched.
    #[test]
    fn for_script_set_local_float_0x00703df0_reads_the_float_table_alone() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.ints.declare("N".into(), 3);
        set_local_float(&mut world, "N", 4.5);
        let locals = &world.get(hero).unwrap().locals;
        assert!(!locals.floats.contains_key("N"));
        assert_eq!(locals.ints.get("N"), Some(&3));
        assert!(!locals.ints.is_changed("N"));
    }

    /// ForScript_SetLocalFloat (0x00703DF0): a non-zero flag sets the record's changed byte (`MOV byte [EAX+0x10], 1` at
    /// 0x00703E13); SETLOCALFLOAT passes 1 (`PUSH 0x1` at 0x00656549), so a script's set marks a declared variable changed.
    #[test]
    fn for_script_set_local_float_0x00703df0_flag_1_sets_the_changed_byte() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.floats.declare("F".into(), 1.0);
        assert!(!world.get(hero).unwrap().locals.floats.is_changed("F"));
        set_local_float(&mut world, "F", 4.5);
        assert!(world.get(hero).unwrap().locals.floats.is_changed("F"));
    }

    /// ForScript_SetLocalFloat (0x00703DF0): a flag of 0 stores the value and leaves the changed byte as it was (`JZ` at
    /// 0x00703E11): clear stays clear, set stays set.
    #[test]
    fn for_script_set_local_float_0x00703df0_flag_0_leaves_the_changed_byte() {
        let mut locals = crate::world::state::script_variables::Locals::default();
        locals.floats.declare("CLEAR".into(), 1.0);
        locals.floats.insert("SET".into(), 1.0);
        locals.floats.set_local("CLEAR".into(), 2.0, false);
        locals.floats.set_local("SET".into(), 3.0, false);
        assert_eq!(locals.floats.get("CLEAR"), Some(&2.0));
        assert_eq!(locals.floats.get("SET"), Some(&3.0));
        assert!(!locals.floats.is_changed("CLEAR"));
        assert!(locals.floats.is_changed("SET"));
    }

    /// SetLocalString (SETLOCALSTRING 0x00656750 into ForScript_SetLocalString 0x00703E30, create 0 and flag 1) run by a
    /// script on the hero, with the locals declared first.
    fn set_local_string(world: &mut World, name: &str, value: &str) {
        let hero = world.hero();
        let ops = vec![
            Op::Const(text(value)),
            Op::Const(text(name)),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_LOCAL_STRING,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        let mut functions = Functions::new(world);
        functions.data = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
    }

    /// ForScript_SetLocalString (0x00703E30): a string set on a name the string table holds replaces its value
    /// (`std::wstring::operator=` at 0x00703E50 on the record's +0xC).
    #[test]
    fn for_script_set_local_string_0x00703e30_replaces_a_held_value() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .strings
            .declare("S".into(), "old".into());
        set_local_string(&mut world, "S", "new");
        assert_eq!(
            world.get(hero).unwrap().locals.strings.get("S").map(String::as_str),
            Some("new")
        );
    }

    /// ForScript_SetLocalString (0x00703E30) with create 0, as SETLOCALSTRING passes it: a name the string table lacks
    /// is not made and nothing is written (`JZ` at 0x00703E46).
    #[test]
    fn for_script_set_local_string_0x00703e30_makes_nothing_with_create_0() {
        let mut world = World::default();
        let hero = world.hero();
        set_local_string(&mut world, "MISSING", "x");
        let strings = &world.get(hero).unwrap().locals.strings;
        assert!(!strings.contains_key("MISSING"));
        assert!(!strings.is_changed("MISSING"));
    }

    /// ForScript_SetLocalString (0x00703E30): a non-zero flag sets the record's changed byte (`MOV byte [ESI+0x10], 1`
    /// at 0x00703E5C); SETLOCALSTRING passes 1, so a script's set marks a declared variable changed.
    #[test]
    fn for_script_set_local_string_0x00703e30_flag_1_sets_the_changed_byte() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .strings
            .declare("S".into(), String::new());
        assert!(!world.get(hero).unwrap().locals.strings.is_changed("S"));
        set_local_string(&mut world, "S", "x");
        assert!(world.get(hero).unwrap().locals.strings.is_changed("S"));
    }

    /// ForScript_SetLocalString (0x00703E30) with create 1 and flag 0, as the VarTable reader (0x00704240) calls it for
    /// a template: a missing name is made with the value, and the changed byte is left as it was (`JZ` at 0x00703E5A):
    /// clear stays clear, set stays set.
    #[test]
    fn for_script_set_local_string_0x00703e30_create_1_flag_0_makes_the_name_unchanged() {
        let mut locals = crate::world::state::script_variables::Locals::default();
        locals.strings.insert("SET".into(), "a".into());
        locals.strings.set_local("NEW".into(), "b".into(), false);
        locals.strings.set_local("SET".into(), "c".into(), false);
        assert_eq!(locals.strings.get("NEW").map(String::as_str), Some("b"));
        assert_eq!(locals.strings.get("SET").map(String::as_str), Some("c"));
        assert!(!locals.strings.is_changed("NEW"));
        assert!(locals.strings.is_changed("SET"));
    }

    /// ForScript_SetLocalString (0x00703E30) looks in the string table alone (`PUSH 0x3` at 0x00703E3A): a name declared
    /// only as an int is missing for the string set, which writes nothing, the int untouched.
    #[test]
    fn for_script_set_local_string_0x00703e30_reads_the_string_table_alone() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.ints.declare("N".into(), 3);
        set_local_string(&mut world, "N", "x");
        let locals = &world.get(hero).unwrap().locals;
        assert!(!locals.strings.contains_key("N"));
        assert_eq!(locals.ints.get("N"), Some(&3));
        assert!(!locals.ints.is_changed("N"));
    }

    /// Runs `SetLocalObject(object, name, value)` by `caller` under a host whose locals are declared first, then
    /// `GetLocalObject(object, name)`: what the read answers.
    fn set_then_get_local_object(world: &mut World, object: u32, name: &str, value: u32) -> Vec<Value> {
        let ops = vec![
            Op::Const(Value::Object(value)),
            Op::Const(text(name)),
            Op::Const(Value::Object(object)),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
            Op::Const(text(name)),
            Op::Const(Value::Object(object)),
            Op::Action {
                command: GET_LOCAL_OBJECT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = object;
        let mut functions = Functions::new(world);
        functions.data = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    }

    /// `ForScript_SetLocalObject` (0x00703E70) looks the name up in the object table alone (type 4, `PUSH 0x4` at
    /// 0x00703E79): an int of the same name does not let it store, and is left as it was.
    #[test]
    fn set_local_object_0x00703e70_looks_in_the_object_table_alone() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.ints.declare("SAME".into(), 5);
        let read = set_then_get_local_object(&mut world, hero, "SAME", hero);
        assert_eq!(read, [Value::Object(OBJECT_INVALID)]);
        let locals = &world.get(hero).unwrap().locals;
        assert!(!locals.objects.contains_key("SAME"));
        assert_eq!(locals.ints.get("SAME"), Some(&5));
        assert!(!locals.ints.is_changed("SAME"));
    }

    /// SETLOCALOBJECT (0x00656A50) asks for no creation: an undeclared name makes FindOrCreateVariable (0x00703BF0) answer
    /// null, and the `JZ` at 0x00703E83 writes nothing; GetLocalObject still answers OBJECT_INVALID.
    #[test]
    fn set_local_object_0x00703e70_makes_no_undeclared_name() {
        let mut world = World::default();
        let hero = world.hero();
        let read = set_then_get_local_object(&mut world, hero, "UNDECLARED", hero);
        assert_eq!(read, [Value::Object(OBJECT_INVALID)]);
        assert!(!world.get(hero).unwrap().locals.objects.contains_key("UNDECLARED"));
    }

    /// A declared object variable takes the id as given (`MOV [EAX+0xC], ECX` at 0x00703E8E), live object or not.
    #[test]
    fn set_local_object_0x00703e70_stores_the_id_as_given() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .objects
            .declare("TARGET".into(), OBJECT_INVALID);
        let read = set_then_get_local_object(&mut world, hero, "TARGET", hero);
        assert_eq!(read, [Value::Object(hero)]);
        let gone = 0x7777;
        assert!(world.get(gone).is_none());
        let read = set_then_get_local_object(&mut world, hero, "TARGET", gone);
        assert_eq!(read, [Value::Object(gone)]);
    }

    /// SETLOCALOBJECT passes the flag 1, so the variable's changed byte is set (0x00703E93) and a save writes it; the
    /// template's declaration (flag 0, `Vars::declare`) leaves it clear.
    #[test]
    fn set_local_object_0x00703e70_sets_the_changed_byte_a_declaration_does_not() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .objects
            .declare("TARGET".into(), OBJECT_INVALID);
        assert!(!world.get(hero).unwrap().locals.objects.is_changed("TARGET"));
        set_then_get_local_object(&mut world, hero, "TARGET", hero);
        assert!(world.get(hero).unwrap().locals.objects.is_changed("TARGET"));
    }

    /// RANDOMFLOAT (0x0064EB20) pops nothing and pushes one float (CALL StackPushFloat at 0x0064EB5D), the world's
    /// RandomFloat stream's next: a cell beneath stays, and two calls go on along the stream.
    #[test]
    fn random_float_0x0064eb20_pops_nothing_and_pushes_the_streams_next_float() {
        use crate::scripting::commands::RANDOM_FLOAT;
        let mut world = World::default();
        let mut expected = world.random;
        let stack = run_command(
            &mut world,
            OBJECT_INVALID,
            vec![
                Op::Const(I(7)),
                Op::Action {
                    command: RANDOM_FLOAT,
                    args: 0,
                },
                Op::Action {
                    command: RANDOM_FLOAT,
                    args: 0,
                },
            ],
        );
        let (first, second) = (expected.unit(), expected.unit());
        assert_eq!(stack, vec![I(7), F(first), F(second)]);
        assert_eq!(
            world.random, expected,
            "the world's stream is left where the two draws put it"
        );
    }

    /// A script command run by `caller`: what it leaves on the stack.
    fn run_command(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
        let mut ops = ops;
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut functions = Functions::new(world);
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    }

    /// Runs `GetEventInteger(event, index)` (0x00650740) with the two cells pushed as given, the event's on top: the run's
    /// answer and what it leaves on the stack.
    fn get_event_integer(
        world: &mut World,
        event: Value,
        index: Value,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(index),
                Op::Const(event),
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    fn kept_event(world: &mut World, ints: Vec<i32>) -> Value {
        let mut e = EventData::new(1);
        e.ints = ints;
        let id = world.keep(EngineData::Event(e));
        Value::Engine(Engine { kind: EVENT, id })
    }

    /// 0x00650740: the event is popped first (StackPopEngineStructure at 0x0065074F), the index after (StackPopInteger at
    /// 0x0065076E); a cell of the wrong type at either fails the command, nothing pushed.
    #[test]
    fn get_event_integer_0x00650740_pops_the_event_then_the_index() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![5, 6]);
        assert_eq!(get_event_integer(&mut world, e.clone(), I(1)), Ok(vec![I(6)]));
        // The two swapped: the top is an int where the event is wanted.
        assert!(get_event_integer(&mut world, I(1), e.clone()).is_err());
        // The index not an int.
        assert!(get_event_integer(&mut world, e, F(1.0)).is_err());
    }

    /// 0x00650740: the null event answers -1 without GetInteger being called (`OR EAX,-1` at 0x0065077A, `JZ` at 0x0065077F).
    #[test]
    fn get_event_integer_0x00650740_answers_minus_one_for_the_null_event() {
        let mut world = World::default();
        let null = Value::Engine(Engine {
            kind: EVENT,
            id: u64::MAX,
        });
        assert_eq!(get_event_integer(&mut world, null.clone(), I(0)), Ok(vec![I(-1)]));
        assert_eq!(get_event_integer(&mut world, null, I(7)), Ok(vec![I(-1)]));
    }

    /// 0x00650740: a valid event answers its int at the index (CDataArrays::GetInteger at 0x00650786).
    #[test]
    fn get_event_integer_0x00650740_answers_the_events_int_at_the_index() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![-1, 42, 9]);
        assert_eq!(get_event_integer(&mut world, e.clone(), I(0)), Ok(vec![I(-1)]));
        assert_eq!(get_event_integer(&mut world, e.clone(), I(1)), Ok(vec![I(42)]));
        assert_eq!(get_event_integer(&mut world, e, I(2)), Ok(vec![I(9)]));
    }

    /// 0x00650740 through CDataArrays::GetInteger (0x00A5A220): an index outside a valid event's int list, past its end or
    /// negative, answers 0, not the null event's -1.
    #[test]
    fn get_event_integer_0x00650740_answers_zero_outside_the_list() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![3]);
        assert_eq!(get_event_integer(&mut world, e.clone(), I(1)), Ok(vec![I(0)]));
        assert_eq!(get_event_integer(&mut world, e.clone(), I(-1)), Ok(vec![I(0)]));
        let empty = kept_event(&mut world, Vec::new());
        assert_eq!(get_event_integer(&mut world, empty, I(0)), Ok(vec![I(0)]));
    }

    /// Runs `SetEventInteger(event, index, value)` (0x006507C0) with the three cells pushed as given, the event's on top:
    /// the run's answer and what it leaves on the stack.
    fn set_event_integer(
        world: &mut World,
        event: Value,
        index: Value,
        value: Value,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(value),
                Op::Const(index),
                Op::Const(event),
                Op::Action {
                    command: SET_EVENT_INTEGER,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// The event a handle stands for, `None` for the null one.
    fn event_of(world: &World, v: &Value) -> Option<EventData> {
        let Value::Engine(Engine { kind: EVENT, id }) = v else {
            panic!("not an event: {v:?}")
        };
        match world.engine(*id) {
            Some(EngineData::Event(e)) => Some(e.clone()),
            _ => None,
        }
    }

    /// 0x006507C0: the event is popped first (0x006507CF), then the index (0x006507EE), then the value (0x00650802), each
    /// an int; a cell of the wrong type at any of them fails the command.
    #[test]
    fn set_event_integer_0x006507c0_pops_the_event_the_index_then_the_value() {
        let mut world = World::default();
        let e = kept_event(&mut world, Vec::new());
        let stack = set_event_integer(&mut world, e.clone(), I(1), I(8)).unwrap();
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, vec![0, 8]);
        assert!(set_event_integer(&mut world, I(1), e.clone(), I(8)).is_err());
        assert!(set_event_integer(&mut world, e.clone(), F(1.0), I(8)).is_err());
        assert!(set_event_integer(&mut world, e, I(1), F(8.0)).is_err());
    }

    /// 0x006507C0: the null event is pushed back null, nothing written (`JZ` at 0x00650810; CopyGameDefinedStructure
    /// 0x00674AF0 copies null as null), so GetEventInteger on it then answers -1.
    #[test]
    fn set_event_integer_0x006507c0_keeps_the_null_event_null() {
        let mut world = World::default();
        let null = Value::Engine(Engine { kind: EVENT, id: 0 });
        let stack = set_event_integer(&mut world, null, I(0), I(5)).unwrap();
        assert_eq!(stack.len(), 1);
        assert_eq!(event_of(&world, &stack[0]), None);
        assert_eq!(get_event_integer(&mut world, stack[0].clone(), I(0)), Ok(vec![I(-1)]));
    }

    /// CopyGameDefinedStructure (0x00674AF0): a null event (type 0) copies as null (`JZ 0x00674c5b` at 0x00674B20,
    /// `XOR EAX,EAX` at 0x00674C5B), so the handle a setter pushes back is the null one, not a default event.
    #[test]
    fn copy_game_defined_structure_0x00674af0_copies_the_null_event_as_null() {
        let mut world = World::default();
        let null = Value::Engine(Engine { kind: EVENT, id: 0 });
        let stack = set_event_integer(&mut world, null.clone(), I(1), I(7)).unwrap();
        assert_eq!(stack, vec![null]);
    }

    /// CopyGameDefinedStructure (0x00674AF0): an event (type 0) is copied whole into new memory (CScriptEvent_copy
    /// 0x0069CB10, called at 0x00674B47): a change to the copy leaves the original's values as they were.
    #[test]
    fn copy_game_defined_structure_0x00674af0_copies_an_event_apart_from_the_original() {
        let mut world = World::default();
        let original = kept_event(&mut world, vec![5, 6]);
        let stack = set_event_integer(&mut world, original.clone(), I(0), I(9)).unwrap();
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, vec![9, 6]);
        assert_eq!(event_of(&world, &original).unwrap().ints, vec![5, 6]);
        assert_eq!(get_event_integer(&mut world, original, I(0)), Ok(vec![I(5)]));
    }

    /// 0x006507C0: a valid event's copy is pushed with the value at the index, its type, creator, target and other lists
    /// as they were.
    #[test]
    fn set_event_integer_0x006507c0_stores_the_value_in_a_copy() {
        let mut world = World::default();
        let mut start = EventData::new(1001);
        start.creator = 7;
        start.target = 9;
        start.ints = vec![1, 2, 3];
        start.floats = vec![0.5];
        start.objects = vec![4];
        start.strings = vec!["a".into()];
        let id = world.keep(EngineData::Event(start.clone()));
        let e = Value::Engine(Engine { kind: EVENT, id });
        let stack = set_event_integer(&mut world, e, I(1), I(20)).unwrap();
        let got = event_of(&world, &stack[0]).unwrap();
        let mut want = start;
        want.ints = vec![1, 20, 3];
        assert_eq!(got, want);
    }

    /// 0x006507C0 through CDataArrays::SetInteger (0x00A5B710): an index past the end grows the list to it, the new slots 0.
    #[test]
    fn set_event_integer_0x006507c0_grows_the_list_with_zeros() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![6]);
        let stack = set_event_integer(&mut world, e, I(3), I(-4)).unwrap();
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, vec![6, 0, 0, -4]);
    }

    /// 0x006507C0 through CDataArrays::SetInteger (0x00A5B710): -1, taken unsigned, resizes the list to 0.
    #[test]
    fn set_event_integer_0x006507c0_index_minus_one_empties_the_list() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![1, 2]);
        let stack = set_event_integer(&mut world, e, I(-1), I(9)).unwrap();
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, Vec::<i32>::new());
    }

    /// 0x006507C0: the write goes to the popped copy (0x0065081C), so the event passed in still reads its old ints.
    #[test]
    fn set_event_integer_0x006507c0_leaves_the_passed_event_unchanged() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![1, 2]);
        let stack = set_event_integer(&mut world, e.clone(), I(0), I(9)).unwrap();
        assert_eq!(event_of(&world, &e).unwrap().ints, vec![1, 2]);
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, vec![9, 2]);
        assert_eq!(get_event_integer(&mut world, e, I(0)), Ok(vec![I(1)]));
    }

    /// Runs `GetEventFloat(event, index)` (0x00650860) with the two cells pushed as given, the event's on top: the run's
    /// answer and what it leaves on the stack.
    fn run_get_event_float(
        world: &mut World,
        event: Value,
        index: Value,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(index),
                Op::Const(event),
                Op::Action {
                    command: GET_EVENT_FLOAT,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    fn kept_float_event(world: &mut World, floats: Vec<f32>) -> Value {
        let mut e = EventData::new(1);
        e.floats = floats;
        let id = world.keep(EngineData::Event(e));
        Value::Engine(Engine { kind: EVENT, id })
    }

    /// 0x00650860: the event is popped first (0x0065086F), the index after (StackPopInteger at 0x0065088E); a cell of the
    /// wrong type at either fails the command.
    #[test]
    fn get_event_float_0x00650860_pops_the_event_then_the_index() {
        let mut world = World::default();
        let e = kept_float_event(&mut world, vec![0.5, 2.5]);
        assert_eq!(run_get_event_float(&mut world, e.clone(), I(1)), Ok(vec![F(2.5)]));
        assert!(run_get_event_float(&mut world, I(1), e.clone()).is_err());
        assert!(run_get_event_float(&mut world, e, F(1.0)).is_err());
    }

    /// 0x00650860: the event's float at the index, pushed as a float (GetFloat 0x00A5A250 reads the float list at `[ECX+8]`,
    /// 0x00A5A250; StackPushFloat at 0x006508B6), whatever the event's ints hold.
    #[test]
    fn get_event_float_0x00650860_answers_the_events_float_at_the_index() {
        let mut world = World::default();
        let mut ev = EventData::new(1);
        ev.ints = vec![7, 8, 9];
        ev.floats = vec![-1.25, 3.0, 0.75];
        let id = world.keep(EngineData::Event(ev));
        let e = Value::Engine(Engine { kind: EVENT, id });
        assert_eq!(run_get_event_float(&mut world, e.clone(), I(0)), Ok(vec![F(-1.25)]));
        assert_eq!(run_get_event_float(&mut world, e.clone(), I(1)), Ok(vec![F(3.0)]));
        assert_eq!(run_get_event_float(&mut world, e, I(2)), Ok(vec![F(0.75)]));
    }

    /// 0x00650860 through GetFloat (0x00A5A250): an index past the end, a negative one (the unsigned `JNC` at 0x00A5A26C)
    /// and any index of an event with no floats answer 0.0 (`FLDZ` at 0x00A5A279).
    #[test]
    fn get_event_float_0x00650860_answers_zero_outside_the_list() {
        let mut world = World::default();
        let e = kept_float_event(&mut world, vec![4.0]);
        assert_eq!(run_get_event_float(&mut world, e.clone(), I(1)), Ok(vec![F(0.0)]));
        assert_eq!(run_get_event_float(&mut world, e, I(-1)), Ok(vec![F(0.0)]));
        let empty = kept_float_event(&mut world, Vec::new());
        assert_eq!(run_get_event_float(&mut world, empty, I(0)), Ok(vec![F(0.0)]));
    }

    /// `ForScript_GetLocalLocation` (0x00702FE0): a local location never set is the default `CScriptLocation` (0x007ABD00, called at
    /// 0x0070301B), whose empty orientation reads back as the facing -90 (GetFacingFromLocation 0x0065B630), not 0.
    #[test]
    fn get_local_location_0x00702fe0_gives_the_default_location_for_an_unset_name() {
        let mut world = World::default();
        let hero = world.hero();
        let ops = vec![
            Op::Const(text("NEVER_SET")),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: GET_LOCAL_LOCATION,
                args: 2,
            },
            Op::Action {
                command: GET_FACING_FROM_LOCATION,
                args: 1,
            },
        ];
        let stack = run_command(&mut world, hero, ops);
        let [Value::Float(facing)] = stack[..] else {
            panic!("{stack:?}")
        };
        assert!((facing + 90.0).abs() < 1e-3, "{facing}");
    }

    /// `ForScript_SetAutoLevelUp` (0x00719B10): the gate is the creature's party data (+0x1B4, tested at 0x00719B17), not the
    /// party pool: the hero has the data and is no pool member, and a creature with none keeps its 0.
    #[test]
    fn set_auto_level_up_0x00719b10_needs_party_data_not_pool_membership() {
        let mut world = World::default();
        let hero = world.hero();
        world.interface.quickbars.insert(hero, Default::default());
        let set_and_get = |world: &mut World, o: u32| {
            let ops = vec![
                Op::Const(Value::Int(2)),
                Op::Const(Value::Object(o)),
                Op::Action {
                    command: SET_AUTO_LEVEL_UP,
                    args: 2,
                },
                Op::Const(Value::Object(o)),
                Op::Action {
                    command: GET_AUTO_LEVEL_UP,
                    args: 1,
                },
            ];
            run_command(world, hero, ops)
        };
        assert_eq!(set_and_get(&mut world, hero), [Value::Int(2)]);
        let other = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            world.get(hero).unwrap().area,
            Vec3::ZERO,
        );
        assert_eq!(set_and_get(&mut world, other), [Value::Int(0)]);
    }

    /// Runs `command` with `cells` pushed (the last on top) and the count the instruction carries.
    fn run_action(command: u16, cells: Vec<Value>, count: u8) -> (Result<(), String>, Vec<Value>, Vec<String>) {
        let mut world = World::default();
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action { command, args: count });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        let result = machine.run(&script, &mut functions).map_err(|e| e.to_string());
        let log = functions.log.clone();
        (result, machine.stack().to_vec(), log)
    }

    /// `ScriptCommand::StringToInt` (0x0064F510) run on one string: the int it pushes.
    fn string_to_int(s: &str) -> i32 {
        let (result, stack, _) = run_action(STRING_TO_INT, vec![text(s)], 1);
        result.unwrap();
        match stack[..] {
            [Value::Int(i)] => i,
            ref other => panic!("{other:?}"),
        }
    }

    /// A decimal string is read as its int, with its sign.
    #[test]
    fn string_to_int_0x0064f510_reads_a_decimal_int() {
        assert_eq!(string_to_int("42"), 42);
        assert_eq!(string_to_int("-17"), -17);
        assert_eq!(string_to_int("+5"), 5);
        assert_eq!(string_to_int("0"), 0);
    }

    /// `wcstol` (0x004C0950) skips leading blanks and stops at the first character that is no digit.
    #[test]
    fn string_to_int_0x0064f510_skips_blanks_and_ignores_what_follows_the_digits() {
        assert_eq!(string_to_int("  12abc"), 12);
        assert_eq!(string_to_int("\t\n-8"), -8);
        assert_eq!(string_to_int("3.9"), 3);
        assert_eq!(string_to_int("7 8"), 7);
    }

    /// Base 0 (`PUSH 0x0` at 0x004C0975): `0x`/`0X` reads hex, a leading 0 octal, so "09" stops at the 9.
    #[test]
    fn string_to_int_0x0064f510_takes_the_base_from_the_prefix() {
        assert_eq!(string_to_int("0x1F"), 31);
        assert_eq!(string_to_int("0XfF"), 255);
        assert_eq!(string_to_int("-0x10"), -16);
        assert_eq!(string_to_int("010"), 8);
        assert_eq!(string_to_int("09"), 0);
    }

    /// No digits is 0, the empty string included; nothing reports the failure.
    #[test]
    fn string_to_int_0x0064f510_of_no_digits_is_zero() {
        for s in ["", "abc", "-", "+", "x5", " ", "--5"] {
            assert_eq!(string_to_int(s), 0, "{s:?}");
        }
    }

    /// Past a 32-bit long the value is clamped to its end, never wrapped; i32::MIN itself is read exactly.
    #[test]
    fn string_to_int_0x0064f510_clamps_past_the_long_range() {
        assert_eq!(string_to_int("2147483647"), i32::MAX);
        assert_eq!(string_to_int("2147483648"), i32::MAX);
        assert_eq!(string_to_int("99999999999999999999999"), i32::MAX);
        assert_eq!(string_to_int("-2147483648"), i32::MIN);
        assert_eq!(string_to_int("-2147483649"), i32::MIN);
        assert_eq!(string_to_int("0xFFFFFFFF"), i32::MAX);
    }

    /// One string popped, one int pushed (StackPushInteger at 0x0064F587); the cell below is left as it was.
    #[test]
    fn string_to_int_0x0064f510_pushes_one_int_and_leaves_the_cell_below() {
        let (result, stack, _) = run_action(STRING_TO_INT, vec![text("below"), text("12")], 1);
        result.unwrap();
        assert_eq!(stack, [text("below"), Value::Int(12)]);
    }

    /// A top that is not a string fails StackPopString (0x0064F55A): the command fails (-0x27F at 0x0064F574) and pushes
    /// no int.
    #[test]
    fn string_to_int_0x0064f510_of_a_cell_that_is_not_a_string_fails_and_pushes_nothing() {
        for top in [Value::Float(12.0), Value::Object(7)] {
            let (result, stack, _) = run_action(STRING_TO_INT, vec![top.clone()], 1);
            assert!(result.is_err(), "{top:?}");
            assert!(
                !stack.iter().any(|v| matches!(v, Value::Int(_))),
                "no int pushed: {stack:?}"
            );
        }
    }

    /// `ScriptCommand::PRINTTOLOGWINDOW` (0x0064E370): the second string is popped only with 2 arguments or more (`CMP argcount,2 /
    /// JL`, 0x0064E3D6), so a call of one leaves the cell below alone.
    #[test]
    fn printtologwindow_0x0064e370_pops_the_second_string_only_with_two_arguments() {
        let (result, stack, _) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(7), text("hello")], 1);
        result.unwrap();
        assert_eq!(stack, [Value::Int(7)], "one cell popped");
        let (result, stack, _) = run_action(PRINT_TO_LOG_WINDOW, vec![text("prefix"), text("hello")], 2);
        result.unwrap();
        assert!(stack.is_empty());
        let (result, _, _) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(1), text("hello")], 2);
        assert!(result.is_err(), "a wrong-typed second pop fails (-639)");
    }

    /// `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230): with one argument the text alone is popped (StackPopString at
    /// 0x006D4280), the `JL` at 0x006D42A2 skips the second pop, and the command succeeds (0 at 0x006D434C), the cell below
    /// left on the stack.
    #[test]
    fn printtologwindow_0x006d4230_one_argument_pops_the_text_alone() {
        let (result, stack, log) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(7), text("hello")], 1);
        result.unwrap();
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!(log, ["hello"]);
    }

    /// `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230): with two arguments (`CMP nArgs,2 / JL`, 0x006D4292-0x006D42A2)
    /// the prefix is popped after the text (0x006D42AF), both consumed, and the command succeeds.
    #[test]
    fn printtologwindow_0x006d4230_two_arguments_pop_text_then_prefix() {
        let (result, stack, log) = run_action(
            PRINT_TO_LOG_WINDOW,
            vec![Value::Int(3), text("prefix"), text("hello")],
            2,
        );
        result.unwrap();
        assert_eq!(stack, [Value::Int(3)], "two cells popped, the third left");
        assert_eq!(log, ["hello"], "the text is the top cell, the prefix the one under it");
    }

    /// `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230): a first pop that fails (`JZ` at 0x006D4287) is the script's -639
    /// (0x006D42DC); nothing is printed.
    #[test]
    fn printtologwindow_0x006d4230_a_failed_text_pop_fails_the_command() {
        let (result, _, log) = run_action(PRINT_TO_LOG_WINDOW, vec![text("prefix"), Value::Int(7)], 2);
        assert!(result.is_err());
        assert!(log.is_empty());
        let (result, _, log) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(7)], 1);
        assert!(result.is_err());
        assert!(log.is_empty());
    }

    /// `ClientScriptCommand::PRINTTOLOGWINDOW` (0x006D4230): with two arguments a second pop that fails (the `JNZ` at
    /// 0x006D42B6 not taken) is the script's -639 (0x006D42C8 to 0x006D42DC); nothing is printed.
    #[test]
    fn printtologwindow_0x006d4230_a_failed_prefix_pop_fails_the_command() {
        let (result, _, log) = run_action(PRINT_TO_LOG_WINDOW, vec![Value::Int(1), text("hello")], 2);
        assert!(result.is_err());
        assert!(log.is_empty());
    }

    /// `ScriptCommand::SENDGAMEEVENTTORUNDB` (0x0064E4E0): an int, two objects, two ints and two strings, and a third string only
    /// with 8 arguments (`CMP argcount,8 / JL`, 0x0064E64D); each pop's type is checked (0x0064E6E9: a failure is -639).
    #[test]
    fn sendgameeventtorundb_0x0064e4e0_pops_seven_or_eight_cells_by_type() {
        // The top of the stack is the last cell: the first pop is the int.
        let seven = vec![
            text("b"),
            text("a"),
            Value::Int(1),
            Value::Int(2),
            Value::Object(3),
            Value::Object(4),
            Value::Int(5),
        ];
        let mut below = vec![Value::Int(99)];
        below.extend(seven.clone());
        let (result, stack, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, below, 7);
        result.unwrap();
        assert_eq!(stack, [Value::Int(99)], "seven popped, the cell below kept");
        let mut eight = vec![Value::Int(99), text("c")];
        eight.extend(seven.clone());
        let (result, stack, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, eight, 8);
        result.unwrap();
        assert_eq!(stack, [Value::Int(99)]);
        let mut wrong = seven;
        wrong[6] = text("not an int");
        let (result, _, _) = run_action(SEND_GAME_EVENT_RUN_DATABASE, wrong, 7);
        assert!(result.is_err());
    }

    /// `ScriptCommand::PROBE` (0x0064E8B0): pops a string and a float and writes nothing, the log included.
    #[test]
    fn probe_0x0064e8b0_pops_and_logs_nothing() {
        let (result, stack, log) = run_action(PROBE, vec![Value::Float(1.5), text("x")], 2);
        result.unwrap();
        assert!(stack.is_empty());
        assert!(log.is_empty(), "no log line (0x0064E8F0)");
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): n = 0 draws nothing; a negative n divides the next word by 2^32 - |n| unsigned
    /// (0x0064EAEA) and negates the remainder (0x0064EAF2), the draw consumed.
    #[test]
    fn random_0x0064eab0_negative_n_draws_and_negates() {
        let mut world = World::default();
        let mut twin = world.random;
        let word = twin.next_word();
        let ops = vec![
            Op::Const(Value::Int(-10)),
            Op::Action {
                command: RANDOM,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        let expected = ((word % (-10i32 as u32)) as i32).wrapping_neg();
        assert_eq!(machine.stack(), [Value::Int(expected)]);
        assert_eq!(world.random.next_word(), twin.next_word(), "exactly one word was drawn");
        let (_, stack, _) = run_action(RANDOM, vec![Value::Int(0)], 1);
        assert_eq!(stack, [Value::Int(0)]);
    }

    /// Runs `Random(n)` on `world`, answering the stack it leaves.
    fn run_random(world: &mut World, n: i32) -> Vec<Value> {
        let ops = vec![
            Op::Const(Value::Int(n)),
            Op::Action {
                command: RANDOM,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): n = 0 skips the generator (`JZ 0x0064eaf4` at 0x0064EAD6) and pushes the
    /// zeroed ESI (0x0064EABD): the engine's next word is still the one it would have been.
    #[test]
    fn random_0x0064eab0_zero_answers_zero_and_draws_nothing() {
        let mut world = World::default();
        let mut twin = world.random;
        assert_eq!(run_random(&mut world, 0), [Value::Int(0)]);
        assert_eq!(world.random.next_word(), twin.next_word(), "no word was drawn");
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): a positive n draws one word of the engine's RandomGenerator (Next 0x004E7050)
    /// and pushes its remainder by n (`DIV ECX` at 0x0064EAEA, EDX kept), each call drawing the next word.
    #[test]
    fn random_0x0064eab0_positive_n_is_the_next_word_modulo_n() {
        let mut world = World::default();
        let mut twin = world.random;
        for n in [1, 2, 6, 100, 7919, i32::MAX] {
            let word = twin.next_word();
            assert_eq!(
                run_random(&mut world, n),
                [Value::Int((word % n as u32) as i32)],
                "Random({n})"
            );
        }
        assert_eq!(world.random.next_word(), twin.next_word(), "one word drawn per call");
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): i32::MIN is 0x80000000 to the unsigned `DIV` (0x0064EAEA), so the remainder is
    /// the word's low 31 bits, then negated (0x0064EAF2): never positive.
    #[test]
    fn random_0x0064eab0_most_negative_n_negates_the_low_31_bits() {
        let mut world = World::default();
        let mut twin = world.random;
        for _ in 0..8 {
            let word = twin.next_word();
            let expected = -((word & 0x7FFF_FFFF) as i32);
            assert_eq!(run_random(&mut world, i32::MIN), [Value::Int(expected)]);
        }
    }

    /// `ScriptCommand::RANDOM` (0x0064EAB0): one int popped (StackPopInteger at 0x0064EABF), one int pushed
    /// (StackPushInteger at 0x0064EAFB); the cell below the argument is left as it was.
    #[test]
    fn random_0x0064eab0_pops_one_int_and_pushes_one() {
        let (result, stack, _) = run_action(RANDOM, vec![text("below"), Value::Int(5)], 1);
        result.unwrap();
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], text("below"));
        assert!(matches!(stack[1], Value::Int(0..=4)), "{:?}", stack[1]);
    }

    fn float_of(command: u16, cells: Vec<Value>, count: u8) -> f32 {
        let (result, stack, _) = run_action(command, cells, count);
        result.unwrap();
        match stack.as_slice() {
            [Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// `ScriptCommand::POW` (0x0064EF00): a zero base and an exponent that is not >= 0 (a NaN too: `FCOM`/`TEST AH,1` at
    /// 0x0064EF4D counts unordered as less) answer 0.0.
    #[test]
    fn pow_0x0064ef00_zero_base_with_a_nan_exponent_is_zero() {
        // The base is popped first, so it is pushed last.
        assert_eq!(float_of(POW, vec![Value::Float(f32::NAN), Value::Float(0.0)], 2), 0.0);
        assert_eq!(float_of(POW, vec![Value::Float(-1.0), Value::Float(0.0)], 2), 0.0);
        assert_eq!(float_of(POW, vec![Value::Float(3.0), Value::Float(2.0)], 2), 8.0);
    }

    /// `ScriptCommand::INTTOFLOAT` (0x0064F3A0): the int popped (StackPopInteger at 0x0064F3AD) is pushed as the same
    /// value in a float (FILD 0x0064F3C1, StackPushFloat at 0x0064F3D6); the cell below the argument is left as it was.
    #[test]
    fn inttofloat_0x0064f3a0_pushes_the_int_as_a_float() {
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(7)], 1), 7.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(-3)], 1), -3.0);
        let (result, stack, _) = run_action(INT_TO_FLOAT, vec![text("below"), Value::Int(12)], 1);
        result.unwrap();
        assert_eq!(stack, [text("below"), Value::Float(12.0)]);
    }

    /// `ScriptCommand::INTTOFLOAT` (0x0064F3A0): an int past a float's 24 bits is rounded to the nearest float, a tie to
    /// the even one, by the `FSTP float ptr` at 0x0064F3CB.
    #[test]
    fn inttofloat_0x0064f3a0_rounds_a_wide_int_to_nearest_even() {
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(16_777_217)], 1), 16_777_216.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(16_777_219)], 1), 16_777_220.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(16_777_221)], 1), 16_777_220.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(i32::MAX)], 1), 2_147_483_648.0);
        assert_eq!(float_of(INT_TO_FLOAT, vec![Value::Int(i32::MIN)], 1), -2_147_483_648.0);
    }

    /// `ScriptCommand::INTTOFLOAT` (0x0064F3A0): FILD of 0 is +0.0, not -0.0.
    #[test]
    fn inttofloat_0x0064f3a0_zero_is_positive_zero() {
        let f = float_of(INT_TO_FLOAT, vec![Value::Int(0)], 1);
        assert_eq!(f.to_bits(), 0.0f32.to_bits());
    }

    /// `ScriptCommand::INTTOFLOAT` (0x0064F3A0): a failed StackPopInteger (`JNZ` at 0x0064F3B4 not taken) returns -0x27F
    /// at 0x0064F3B6 with nothing pushed: the script fails, on an empty stack or a top cell that is not an int.
    #[test]
    fn inttofloat_0x0064f3a0_fails_when_no_int_is_on_top() {
        let (result, _, _) = run_action(INT_TO_FLOAT, vec![], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(INT_TO_FLOAT, vec![Value::Float(2.0)], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(INT_TO_FLOAT, vec![text("2")], 1);
        assert!(result.is_err());
    }

    /// Runs FloatToInt on `f`, answering the int it leaves alone on the stack.
    fn float_to_int(f: f32) -> i32 {
        let (result, stack, _) = run_action(FLOAT_TO_INT, vec![Value::Float(f)], 1);
        result.unwrap();
        match stack.as_slice() {
            [Value::Int(i)] => *i,
            other => panic!("{other:?}"),
        }
    }

    /// `ScriptCommand::FLOATTOINT` (0x0064F3F0): the float popped (StackPopFloat at 0x0064F3FB) is cut toward zero
    /// (`_ftol2_sse` 0x008E34F0, CVTTSD2SI at 0x008E3505) and pushed (StackPushInteger at 0x0064F41C); the cell below is kept.
    #[test]
    fn floattoint_0x0064f3f0_truncates_toward_zero() {
        assert_eq!(float_to_int(2.9), 2);
        assert_eq!(float_to_int(-2.9), -2);
        assert_eq!(float_to_int(0.5), 0);
        assert_eq!(float_to_int(-0.5), 0);
        let (result, stack, _) = run_action(FLOAT_TO_INT, vec![text("below"), Value::Float(7.75)], 1);
        result.unwrap();
        assert_eq!(stack, [text("below"), Value::Int(7)]);
    }

    /// `ScriptCommand::FLOATTOINT` (0x0064F3F0): a float whose cut fits an i32 converts exactly, at both edges: -2^31 is
    /// i32::MIN itself, and the largest float below 2^31 is 2147483520.
    #[test]
    fn floattoint_0x0064f3f0_converts_exactly_up_to_the_edges() {
        assert_eq!(float_to_int(-2_147_483_648.0), i32::MIN);
        assert_eq!(float_to_int(2_147_483_520.0), 2_147_483_520);
        assert_eq!(float_to_int(-2_147_483_520.0), -2_147_483_520);
    }

    /// `ScriptCommand::FLOATTOINT` (0x0064F3F0): CVTTSD2SI (0x008E3505) gives the integer indefinite, 0x80000000, for a NaN,
    /// an infinity or a value out of an i32's range; Rust's `as` would saturate or give 0 instead.
    #[test]
    fn floattoint_0x0064f3f0_out_of_range_is_the_integer_indefinite() {
        for f in [
            2_147_483_648.0,
            3e9,
            -3e9,
            -2_147_483_904.0,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
        ] {
            assert_eq!(float_to_int(f), i32::MIN, "FloatToInt({f})");
        }
    }

    /// `ScriptCommand::FLOATTOINT` (0x0064F3F0): a failed StackPopFloat (`JNZ` at 0x0064F402 not taken) returns -0x27F at
    /// 0x0064F404 with nothing pushed: the script fails, on an empty stack or a top cell that is not a float.
    #[test]
    fn floattoint_0x0064f3f0_fails_when_no_float_is_on_top() {
        let (result, _, _) = run_action(FLOAT_TO_INT, vec![], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(FLOAT_TO_INT, vec![Value::Int(2)], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(FLOAT_TO_INT, vec![text("2.0")], 1);
        assert!(result.is_err());
    }

    /// Runs IntToString on `i`, answering the stack it leaves.
    fn int_to_string(i: i32) -> Vec<Value> {
        let (result, stack, _) = run_action(INT_TO_STRING, vec![Value::Int(i)], 1);
        result.unwrap();
        stack
    }

    /// `ScriptCommand::INTTOSTRING` (0x0064F440): the int popped (StackPopInteger at 0x0064F48A) is written as plain decimal
    /// digits (ForScript_IntToString 0x004C2B10) and pushed as one string (StackPushString at 0x0064F4C4); the cell below
    /// is kept.
    #[test]
    fn inttostring_0x0064f440_pushes_the_plain_decimal_digits() {
        assert_eq!(int_to_string(0), [text("0")]);
        assert_eq!(int_to_string(42), [text("42")]);
        assert_eq!(int_to_string(1000000), [text("1000000")]);
        let (result, stack, _) = run_action(INT_TO_STRING, vec![Value::Float(1.0), Value::Int(9)], 1);
        result.unwrap();
        assert_eq!(stack, [Value::Float(1.0), text("9")]);
    }

    /// `ScriptCommand::INTTOSTRING` (0x0064F440): a negative int is '-' then its digits.
    #[test]
    fn inttostring_0x0064f440_writes_a_negative_with_a_minus() {
        assert_eq!(int_to_string(-7), [text("-7")]);
        assert_eq!(int_to_string(-120), [text("-120")]);
    }

    /// `ScriptCommand::INTTOSTRING` (0x0064F440): ForScript_IntToString's 31-character buffer (0x004C2B30) holds every int
    /// whole, the extremes included.
    #[test]
    fn inttostring_0x0064f440_writes_the_extremes_whole() {
        assert_eq!(int_to_string(i32::MIN), [text("-2147483648")]);
        assert_eq!(int_to_string(i32::MAX), [text("2147483647")]);
    }

    /// `ScriptCommand::INTTOSTRING` (0x0064F440): a failed StackPopInteger (`JNZ` at 0x0064F491 not taken) returns -0x27F at
    /// 0x0064F4A4 with nothing pushed: the script fails, on an empty stack or a top cell that is not an int.
    #[test]
    fn inttostring_0x0064f440_fails_when_no_int_is_on_top() {
        let (result, _, _) = run_action(INT_TO_STRING, vec![], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(INT_TO_STRING, vec![Value::Float(3.0)], 1);
        assert!(result.is_err());
        let (result, _, _) = run_action(INT_TO_STRING, vec![text("3")], 1);
        assert!(result.is_err());
    }

    /// `ScriptCommand::FEETTOMETERS` (0x0064FD70) and `YARDSTOMETERS` (0x0064FDD0) multiply in double (`FMUL qword ptr`) and round
    /// once to a float.
    #[test]
    fn feettometers_0x0064fd70_and_yardstometers_0x0064fdd0_round_the_double_product_once() {
        for x in [1.0f32, 3.3, 7.77, 12345.678, 0.1, 1e-3, 99.99] {
            assert_eq!(
                float_of(FEET_TO_METERS, vec![Value::Float(x)], 1),
                (f64::from(x) * 0.3048) as f32
            );
            assert_eq!(
                float_of(YARDS_TO_METERS, vec![Value::Float(x)], 1),
                (f64::from(x) * 0.9114) as f32
            );
        }
    }

    /// `ScriptCommand::YARDSTOMETERS` (0x0064FDD0): the factor at 0x00B07DA0 is 0.9114, not the true 0.9144 metres per
    /// yard; the exe's error is kept.
    #[test]
    fn yardstometers_0x0064fdd0_uses_the_exes_factor_0_9114() {
        assert_eq!(float_of(YARDS_TO_METERS, vec![Value::Float(1.0)], 1), 0.9114f64 as f32);
        let hundred = float_of(YARDS_TO_METERS, vec![Value::Float(100.0)], 1);
        assert_eq!(hundred, (100.0f64 * 0.9114) as f32);
        assert_ne!(hundred, (100.0f64 * 0.9144) as f32);
    }

    /// `ScriptCommand::ANGLETOVECTOR` (0x0064F260): the angle times the exe's pi/180 is stored to a float (0x0064F2B4) before it
    /// is sin/cos'd.
    #[test]
    fn angletovector_0x0064f260_rounds_the_angle_to_a_float_first() {
        for degrees in [10.0f32, 33.3, 91.7, 359.9, -12.5] {
            let (result, stack, _) = run_action(ANGLE_TO_VECTOR, vec![Value::Float(degrees)], 1);
            result.unwrap();
            let a = f64::from((-f64::from(degrees) * f64::from_bits(0x3F91_DF45_C000_0000)) as f32);
            assert_eq!(
                stack,
                [
                    Value::Float(a.sin() as f32),
                    Value::Float(a.cos() as f32),
                    Value::Float(0.0)
                ]
            );
        }
    }

    /// `ScriptCommand::STRINGTOFLOAT` (0x0064F7C0): the CRT reads `D` and `d` as exponent letters (0x0064F82B) as it does `E`.
    #[test]
    fn stringtofloat_0x0064f7c0_reads_d_as_an_exponent() {
        assert_eq!(float_of(STRING_TO_FLOAT, vec![text("1d2")], 1), 100.0);
        assert_eq!(float_of(STRING_TO_FLOAT, vec![text("1.5D-1")], 1), 0.15);
        assert_eq!(float_of(STRING_TO_FLOAT, vec![text("1e2")], 1), 100.0);
        assert_eq!(
            float_of(STRING_TO_FLOAT, vec![text("1d")], 1),
            1.0,
            "no digits after the letter: it is junk"
        );
    }

    /// `ScriptCommand::VECTORTOSTRING` (0x0064F9D0): "%f %f %f" of the CRT, a tie rounded away from zero (Rust's rounds to even)
    /// and a value that is not finite in the CRT's words.
    #[test]
    fn vectortostring_0x0064f9d0_formats_as_the_crt_does() {
        let s = |v: Vec3| {
            let (result, stack, _) = run_action(
                VECTOR_TO_STRING,
                v.to_array().iter().map(|&f| Value::Float(f)).collect(),
                1,
            );
            result.unwrap();
            match stack.as_slice() {
                [Value::String(s)] => s.to_string(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            s(Vec3::new(0.0078125, 1.0, -2.5)),
            "0.007813 1.000000 -2.500000",
            "the tie at 0.0078125 goes up"
        );
        assert_eq!(
            s(Vec3::new(0.0234375, 0.5, 123_456.79)),
            "0.023438 0.500000 123456.789063"
        );
        assert_eq!(
            s(Vec3::new(f32::INFINITY, f32::NEG_INFINITY, 0.0)),
            "1.#INF00 -1.#INF00 0.000000"
        );
        assert_eq!(
            s(Vec3::new(f32::from_bits(0xFFC0_0000), f32::NAN, -0.0)),
            "-1.#IND00 1.#QNAN0 -0.000000"
        );
    }

    /// `CVirtualMachine::RunScript` (0x00A31E70) answers 0 for a run that leaves the stack other than as it began or with one
    /// cell more (the compares at 0x00A3201B and 0x00A32061, the answer 0 at 0x00A32075): a script returning a value or nothing is
    /// run, one leaving two cells is not.
    #[test]
    fn run_script_0x00a31e70_counts_only_a_balanced_leaving_as_run() {
        let left = |cells: i32| {
            let mut ops: Vec<Op> = (0..cells).map(|i| Op::Const(Value::Int(i))).collect();
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine
                .run(&script, &mut Functions::new(&mut World::default()))
                .unwrap();
            machine.left_balanced()
        };
        assert!(left(0), "void main");
        assert!(left(1), "a returned value");
        assert!(!left(2), "an unbalanced stack");
    }

    /// `GetLocalCommand` (0x00657500) pushes the null command (0x00657620, the pointer 0) for a variable never set: a command of
    /// type 0, as `GetCommandType` reads a null one. A command set on the object comes back as it was.
    #[test]
    fn get_local_command_0x00657500_gives_the_null_command_for_an_unset_name() {
        let mut w = World::default();
        let hero = w.hero();
        let get = |w: &mut World| {
            let ops = vec![
                Op::Const(text("never")),
                Op::Const(Value::Object(hero)),
                Op::Action {
                    command: GET_LOCAL_COMMAND,
                    args: 2,
                },
                Op::Action {
                    command: GET_COMMAND_TYPE,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = hero;
            machine.run(&script, &mut Functions::new(w)).unwrap();
            machine.stack().to_vec()
        };
        assert_eq!(get(&mut w), [Value::Int(0)]);
    }

    /// `SetLocalPlayer` (0x00657070) leaves an object whose class has no variable table (the party, 0x00657166: slot 0x18 is
    /// `Stub::ReturnZero`) as it was, even where the name is declared; a creature's declared name takes the value (0x006571A9,
    /// create 0).
    #[test]
    fn set_local_player_0x00657070_writes_only_where_the_class_has_a_table() {
        use crate::scripting::value::Engine;
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let hero = w.hero();
        let party = w.add(ObjectType::Party, "p", "p", w.module(), Vec3::ZERO);
        let before = Value::Engine(Engine { kind: 0x15, id: 0 });
        let given = Value::Engine(Engine { kind: 0x15, id: 9 });
        for o in [hero, party] {
            w.get_mut(o).unwrap().locals.players.insert("P".into(), before.clone());
            let ops = vec![
                Op::Const(given.clone()),
                Op::Const(text("P")),
                Op::Const(Value::Object(o)),
                Op::Action {
                    command: SET_LOCAL_PLAYER,
                    args: 3,
                },
                Op::Const(given.clone()),
                Op::Const(text("UNDECLARED")),
                Op::Const(Value::Object(o)),
                Op::Action {
                    command: SET_LOCAL_PLAYER,
                    args: 3,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = hero;
            let mut functions = Functions::new(&mut w);
            functions.data = Some(&Declared);
            machine.run(&script, &mut functions).unwrap();
        }
        assert_eq!(w.get(hero).unwrap().locals.players.get("P"), Some(&given));
        assert_eq!(w.get(party).unwrap().locals.players.get("P"), Some(&before));
        assert!(!w.get(hero).unwrap().locals.players.contains_key("UNDECLARED"));
    }

    /// `ScriptCommand::EVENT` (0x006580D0, command `EVENT`): a new CScriptEvent (0x0069BAC0) of the popped type, its
    /// creator the script's object, pushed as an engine structure.
    mod event_0x006580d0 {
        use super::*;
        use crate::scripting::commands::{
            EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, GET_EVENT_TARGET, SET_EVENT_INTEGER,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;

        /// The event a pushed handle stands for.
        fn held(w: &World, v: &Value) -> EventData {
            match v {
                Value::Engine(Engine { kind: EVENT, id }) => match w.engine(*id) {
                    Some(EngineData::Event(e)) => e.clone(),
                    other => panic!("no event held: {other:?}"),
                },
                v => panic!("an event wanted, {v:?} found"),
            }
        }

        /// The type is the popped integer (StackPopInteger at 0x00658102, stored at +0x20, 0x0065814F).
        #[test]
        fn event_takes_the_popped_type() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, EVENT_COMMAND, &[I(17)]);
            assert_eq!(out.len(), 1);
            assert_eq!(held(&w, &out[0]).kind, 17);
        }

        /// The creator is the running command's object, OBJECT_SELF (`[EDI+8]` to +0x24, 0x00658152/0x00658156), even
        /// an id that is no object: it is not looked up.
        #[test]
        fn event_creator_is_the_scripts_object() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, EVENT_COMMAND, &[I(1)]);
            assert_eq!(held(&w, &out[0]).creator, hero);
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, &[out[0].clone()]), [O(hero)]);
            let out = call(&mut w, 0x12345, EVENT_COMMAND, &[I(1)]);
            assert_eq!(held(&w, &out[0]).creator, 0x12345);
        }

        /// The target is the constructor's -1 (0x0069BB06), which the handler does not write.
        #[test]
        fn event_target_is_unset() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, EVENT_COMMAND, &[I(1)]);
            assert_eq!(held(&w, &out[0]).target, OBJECT_INVALID);
            assert_eq!(
                call(&mut w, hero, GET_EVENT_TARGET, &[out[0].clone()]),
                [O(OBJECT_INVALID)]
            );
        }

        /// The data lists are empty (CDataArrays::CDataArrays 0x00A59E10 zeroes them): an integer read past them is 0.
        #[test]
        fn event_lists_are_empty() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, EVENT_COMMAND, &[I(1)]);
            let e = held(&w, &out[0]);
            assert!(e.ints.is_empty());
            assert!(e.floats.is_empty());
            assert!(e.objects.is_empty());
            assert!(e.strings.is_empty());
            assert!(e.locations.is_empty());
            assert!(e.effects.is_empty());
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[out[0].clone(), I(0)]), [I(0)]);
        }

        /// A value that is not an integer fails the pop, -639 (0x0065810B): the script fails, no event pushed.
        #[test]
        fn event_fails_on_a_non_integer() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(F(1.0)),
                    Op::Action {
                        command: EVENT_COMMAND,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Engine(_))));
        }

        /// Each call makes its own event (operator_new at 0x00658126): setting an integer on one leaves the other.
        #[test]
        fn event_each_call_is_its_own() {
            let mut w = World::default();
            let hero = w.hero();
            let a = call(&mut w, hero, EVENT_COMMAND, &[I(3)])[0].clone();
            let b = call(&mut w, hero, EVENT_COMMAND, &[I(3)])[0].clone();
            let a = call(&mut w, hero, SET_EVENT_INTEGER, &[a, I(0), I(9)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[a, I(0)]), [I(9)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[b.clone(), I(0)]), [I(0)]);
            assert!(held(&w, &b).ints.is_empty());
        }
    }

    /// `ScriptCommand::ISEVENTVALID` (0x006581B0, command `IS_EVENT_VALID`): TRUE for an event whose type (+0x20) is not 0,
    /// FALSE for one of type 0 and for the null event.
    mod is_event_valid_0x006581b0 {
        use super::*;
        use crate::scripting::commands::{
            EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, IS_EVENT_VALID, SET_EVENT_INTEGER,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;

        fn valid(w: &mut World, event: Value) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, IS_EVENT_VALID, &[event])
        }

        /// A type that is not 0 answers 1 (0x006581D8-0x006581DD), a negative one too.
        #[test]
        fn is_event_valid_answers_true_for_a_nonzero_type() {
            let mut w = World::default();
            let hero = w.hero();
            for kind in [1, 42, -1] {
                let e = call(&mut w, hero, EVENT_COMMAND, &[I(kind)])[0].clone();
                assert_eq!(valid(&mut w, e), [I(1)], "type {kind}");
            }
        }

        /// Type 0 answers 0 (`JZ` at 0x006581DB).
        #[test]
        fn is_event_valid_answers_false_for_type_zero() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(0)])[0].clone();
            assert_eq!(valid(&mut w, e), [I(0)]);
        }

        /// The null event answers 0 (`TEST ECX,ECX / JZ` at 0x006581D4).
        #[test]
        fn is_event_valid_answers_false_for_the_null_event() {
            let mut w = World::default();
            assert_eq!(valid(&mut w, Value::Engine(Engine { kind: EVENT, id: 0 })), [I(0)]);
        }

        /// A value that is not an event fails the pop, -639 (0x006581C6): the script fails, no answer pushed.
        #[test]
        fn is_event_valid_fails_on_a_non_event() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(1)),
                    Op::Action {
                        command: IS_EVENT_VALID,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
            assert!(machine.stack().len() <= 1, "no answer pushed over the argument");
        }

        /// Only the type is read (0x006581D8): a type 0 event with a creator and an integer set still answers 0.
        #[test]
        fn is_event_valid_reads_only_the_type() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(0)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_INTEGER, &[e, I(0), I(9)])[0].clone();
            assert_eq!(
                call(&mut w, hero, GET_EVENT_CREATOR, std::slice::from_ref(&e)),
                [O(hero)]
            );
            assert_eq!(valid(&mut w, e), [I(0)]);
        }
    }

    /// `ScriptCommand::GETCURRENTEVENT` (0x00658210, command `GET_CURRENT_EVENT`): the running object's own current event
    /// (+0x2A8; an area's +0x3C4, the module's +0x390), else the null pointer pushed as it is.
    mod get_current_event_0x00658210 {
        use super::*;
        use crate::scripting::commands::{GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, SET_EVENT_INTEGER};
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;
        use crate::world::state::object::ObjectType;

        fn current(w: &mut World, caller: u32) -> Value {
            let out = call(w, caller, GET_CURRENT_EVENT, &[]);
            assert_eq!(out.len(), 1);
            out[0].clone()
        }

        fn null() -> Value {
            Value::Engine(Engine { kind: EVENT, id: 0 })
        }

        fn handled(creator: u32) -> EventData {
            let mut e = EventData::new(7);
            e.creator = creator;
            e.ints = vec![11, 12];
            e
        }

        /// While handling an event (+0x2A8, 0x00658243) the object reads it: type, creator and data.
        #[test]
        fn get_current_event_answers_the_event_being_handled() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(me).unwrap().current_event = Some(handled(me));
            let e = current(&mut w, me);
            assert_eq!(call(&mut w, me, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(7)]);
            assert_eq!(call(&mut w, me, GET_EVENT_CREATOR, std::slice::from_ref(&e)), [O(me)]);
            assert_eq!(call(&mut w, me, GET_EVENT_INTEGER, &[e, I(1)]), [I(12)]);
        }

        /// The object read is the command's own (`[ECX+8]`, 0x00658210): another with none answers the null event
        /// though one elsewhere is handling an event.
        #[test]
        fn get_current_event_reads_the_running_objects_own() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let other = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
            w.get_mut(me).unwrap().current_event = Some(handled(me));
            assert_eq!(current(&mut w, other), null());
        }

        /// With none the null pointer is pushed (EDI zeroed at 0x0065821C), not a default event: GetEventInteger
        /// answers -1 for it.
        #[test]
        fn get_current_event_with_none_is_the_null_event() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = current(&mut w, me);
            assert_eq!(e, null());
            assert_eq!(call(&mut w, me, GET_EVENT_INTEGER, &[e, I(0)]), [I(-1)]);
        }

        /// A running id that is no game object answers the null event (`JZ` at 0x00658227).
        #[test]
        fn get_current_event_for_no_object_is_the_null_event() {
            let mut w = World::default();
            assert_eq!(current(&mut w, 0x12345), null());
            assert_eq!(current(&mut w, OBJECT_INVALID), null());
        }

        /// The party has no holder (slot 0x18 null, type neither 4 nor 3): the null event even with one set on it.
        #[test]
        fn get_current_event_for_the_party_is_the_null_event() {
            let mut w = World::default();
            let party = w.party();
            w.get_mut(party).unwrap().current_event = Some(handled(party));
            assert_eq!(current(&mut w, party), null());
        }

        /// An area's (+0x3C4, 0x0065825F) and the module's (+0x390, 0x00658278) current events are answered.
        #[test]
        fn get_current_event_answers_an_areas_and_the_modules() {
            let mut w = World::default();
            let module = w.module();
            let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
            w.get_mut(area).unwrap().current_event = Some(EventData::new(3));
            w.get_mut(module).unwrap().current_event = Some(EventData::new(4));
            let e = current(&mut w, area);
            assert_eq!(call(&mut w, area, GET_EVENT_TYPE, &[e]), [I(3)]);
            let e = current(&mut w, module);
            assert_eq!(call(&mut w, module, GET_EVENT_TYPE, &[e]), [I(4)]);
        }

        /// The answer is a copy (StackPushEngineStructure 0x00A2D920): a set on it leaves the object's own event.
        #[test]
        fn get_current_event_answers_a_copy() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(me).unwrap().current_event = Some(handled(me));
            let e = current(&mut w, me);
            let changed = call(&mut w, me, SET_EVENT_INTEGER, &[e, I(0), I(99)])[0].clone();
            assert_eq!(call(&mut w, me, GET_EVENT_INTEGER, &[changed, I(0)]), [I(99)]);
            assert_eq!(w.get(me).unwrap().current_event, Some(handled(me)));
            let again = current(&mut w, me);
            assert_eq!(call(&mut w, me, GET_EVENT_INTEGER, &[again, I(0)]), [I(11)]);
        }
    }

    /// `ScriptCommand::GETEVENTCREATOR` (0x006582A0, command `GET_EVENT_CREATOR`): the event's +0x24 as stored, -1 for the
    /// null event.
    mod get_event_creator_0x006582a0 {
        use super::*;
        use crate::scripting::commands::{EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, SET_EVENT_CREATOR};
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;
        use crate::world::state::object::ObjectType;

        /// The creator field (+0x24, 0x006582D5): Event() made by the hero answers the hero.
        #[test]
        fn get_event_creator_answers_the_creator_field() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let maker = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = call(&mut w, maker, EVENT_COMMAND, &[I(1)])[0].clone();
            assert_eq!(call(&mut w, maker, GET_EVENT_CREATOR, &[e]), [O(maker)]);
        }

        /// The id is pushed as stored, never looked up (StackPushObject at 0x006582DF): one that is no object, set by
        /// SetEventCreator, comes back as it is.
        #[test]
        fn get_event_creator_answers_the_id_as_stored() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_CREATOR, &[e, O(0x12345)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, &[e]), [O(0x12345)]);
        }

        /// The null event answers -1 (`OR ESI,0xffffffff` at 0x006582B7, kept by the `JZ` at 0x006582D3).
        #[test]
        fn get_event_creator_of_the_null_event_is_invalid() {
            let mut w = World::default();
            let hero = w.hero();
            let null = Value::Engine(Engine { kind: EVENT, id: 0 });
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, &[null]), [O(OBJECT_INVALID)]);
        }

        /// A value that is not an event fails the pop, -639 (0x006582C3): the script fails, no answer pushed.
        #[test]
        fn get_event_creator_fails_on_a_non_event() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(O(hero)),
                    Op::Action {
                        command: GET_EVENT_CREATOR,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
            assert!(machine.stack().len() <= 1, "no answer pushed over the argument");
        }
    }

    /// `ScriptCommand::GETEVENTTYPE` (0x00658390, command `GET_EVENT_TYPE`): the event's type (+0x20) as an integer, 0 for
    /// the null event.
    mod get_event_type_0x00658390 {
        use super::*;
        use crate::scripting::commands::{
            EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, GET_EVENT_TYPE, GET_LOCAL_EVENT, SET_EVENT_INTEGER,
            SET_EVENT_TYPE,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;

        fn null() -> Value {
            Value::Engine(Engine { kind: EVENT, id: 0 })
        }

        /// The type field (+0x20, 0x006583B8): Event(n) answers n, and so does an event given type n by SetEventType.
        #[test]
        fn get_event_type_answers_the_type_field() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(23)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(23)]);
            let e = call(&mut w, hero, SET_EVENT_TYPE, &[e, I(41)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[e]), [I(41)]);
        }

        /// The null event answers 0 (`XOR EAX,EAX` at 0x006583B2, kept by the `JZ` at 0x006583B6): handed directly, and
        /// as GetLocalEvent answers it for an object that is not there.
        #[test]
        fn get_event_type_of_the_null_event_is_zero() {
            let mut w = World::default();
            let hero = w.hero();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[null()]), [I(0)]);
            let e = call(
                &mut w,
                hero,
                GET_LOCAL_EVENT,
                &[O(OBJECT_INVALID), Value::String(Arc::from("x"))],
            )[0]
            .clone();
            assert_eq!(e, null());
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[e]), [I(0)]);
        }

        /// A value that is not an event fails the pop, -639 (0x006583A6): the script fails, no answer pushed.
        #[test]
        fn get_event_type_fails_on_a_non_event() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(5)),
                    Op::Action {
                        command: GET_EVENT_TYPE,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
            assert!(machine.stack().len() <= 1, "no answer pushed over the argument");
        }

        /// The event read is left as it was (only a popped copy is read and freed, 0x006583E1): it answers its type,
        /// creator and integers again afterwards.
        #[test]
        fn get_event_type_leaves_the_event() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(9)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_INTEGER, &[e, I(0), I(77)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(9)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(9)]);
            assert_eq!(
                call(&mut w, hero, GET_EVENT_CREATOR, std::slice::from_ref(&e)),
                [O(hero)]
            );
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[e, I(0)]), [I(77)]);
        }
    }

    /// `ScriptCommand::GETEVENTTARGET` (0x00659030, command `GET_EVENT_TARGET`): the event's +0x28 as stored, an object.
    mod get_event_target_0x00659030 {
        use super::*;
        use crate::scripting::commands::{
            EVENT as EVENT_COMMAND, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TARGET, GET_EVENT_TYPE,
            HANDLE_EVENT, PRINT_OBJECT,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;
        use crate::world::state::object::ObjectType;

        /// The one script the delivery test runs, by its name.
        struct One(&'static str, Arc<Script>);

        impl crate::scripting::events::Scripts for One {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == self.0).then(|| self.1.clone())
            }
        }

        /// Event() leaves the target -1 (OBJECT_INVALID); one stored on the event comes back as it is, an id that is no
        /// object too (StackPushObject of +0x28, 0x00659052, never looked up).
        #[test]
        fn get_event_target_answers_the_target_as_stored() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TARGET, &[e]), [O(OBJECT_INVALID)]);
            let mut stored = EventData::new(1);
            stored.target = 0x12345;
            let id = w.keep(EngineData::Event(stored));
            let e = Value::Engine(Engine { kind: EVENT, id });
            assert_eq!(call(&mut w, hero, GET_EVENT_TARGET, &[e]), [O(0x12345)]);
        }

        /// Delivery to a creature (DeliverEventScript 0x006985F0, here by HandleEvent) fills a target of -1 with the
        /// receiver: GetEventTarget(GetCurrentEvent()) in its script answers the creature.
        #[test]
        fn get_event_target_in_a_delivered_script_is_the_receiver() {
            let reader = Script::assemble(
                "t_core",
                vec![
                    Op::Const(Value::Int(0)),
                    Op::Action {
                        command: GET_CURRENT_EVENT,
                        args: 0,
                    },
                    Op::Action {
                        command: GET_EVENT_TARGET,
                        args: 1,
                    },
                    Op::Action {
                        command: PRINT_OBJECT,
                        args: 2,
                    },
                    Op::Retn,
                ],
            );
            let caller = Script::assemble(
                "caller",
                vec![
                    Op::Const(Value::Resource(Arc::from("t_core"))),
                    Op::Const(Value::Int(1001)),
                    Op::Action {
                        command: EVENT_COMMAND,
                        args: 1,
                    },
                    Op::Action {
                        command: HANDLE_EVENT,
                        args: 2,
                    },
                    Op::Retn,
                ],
            );
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let creature = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let mut scripts = One("t_core", Arc::new(reader));
            let mut machine = Machine::default();
            machine.caller = creature;
            let mut functions = Functions::new(&mut w);
            functions.scripts = Some(&mut scripts);
            machine.run(&Arc::new(caller), &mut functions).unwrap();
            assert_eq!(functions.log, [format!("{creature:x}")]);
        }

        /// A value that is not an event fails the pop, -639 (0x00659046): the script fails, no answer pushed.
        #[test]
        fn get_event_target_fails_on_a_non_event() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(O(hero)),
                    Op::Action {
                        command: GET_EVENT_TARGET,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
            assert!(machine.stack().len() <= 1, "no answer pushed over the argument");
        }

        /// The event read is left as it was (only a popped copy is read and freed, 0x0065907B): it answers its target,
        /// type and creator again afterwards.
        #[test]
        fn get_event_target_leaves_the_event() {
            let mut w = World::default();
            let hero = w.hero();
            let mut stored = EventData::new(9);
            stored.target = 0x2222;
            stored.creator = hero;
            let id = w.keep(EngineData::Event(stored));
            let e = Value::Engine(Engine { kind: EVENT, id });
            let one = std::slice::from_ref(&e);
            assert_eq!(call(&mut w, hero, GET_EVENT_TARGET, one), [O(0x2222)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TARGET, one), [O(0x2222)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, one), [I(9)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, one), [O(hero)]);
        }
    }

    /// `ScriptCommand::SETEVENTTYPE` (0x006583F0, command `SET_EVENT_TYPE`): the event's +0x20 set to the popped integer
    /// on a copy, pushed back; the null event pushed back null, unwritten.
    mod set_event_type_0x006583f0 {
        use super::*;
        use crate::scripting::commands::{EVENT as EVENT_COMMAND, GET_EVENT_TYPE, SET_EVENT_INTEGER, SET_EVENT_TYPE};
        use crate::test_support::call;

        fn held(w: &World, v: &Value) -> EventData {
            match v {
                Value::Engine(Engine { kind: EVENT, id }) => match w.engine(*id) {
                    Some(EngineData::Event(e)) => e.clone(),
                    other => panic!("no event held: {other:?}"),
                },
                v => panic!("an event wanted, {v:?} found"),
            }
        }

        fn null() -> Value {
            Value::Engine(Engine { kind: EVENT, id: 0 })
        }

        /// The type is the popped integer (the write at 0x00658432): GetEventType on the answer gives it.
        #[test]
        fn set_event_type_sets_the_type() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(3)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_TYPE, &[e, I(58)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(58)]);
            assert_eq!(held(&w, &e).kind, 58);
        }

        /// Only the type changes (the one write at 0x00658432): creator, target and lists come back as they were.
        #[test]
        fn set_event_type_changes_only_the_type() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(6)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_INTEGER, &[e, I(1), I(8)])[0].clone();
            let before = held(&w, &e);
            let after = call(&mut w, hero, SET_EVENT_TYPE, &[e, I(12)])[0].clone();
            let after = held(&w, &after);
            assert_eq!(after.kind, 12);
            assert_eq!(
                EventData {
                    kind: before.kind,
                    ..after
                },
                before
            );
        }

        /// The answer is a copy: the event given keeps its type (the pop and push copy, 0x006583FF, 0x00658441).
        #[test]
        fn set_event_type_leaves_the_given_event() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(4)])[0].clone();
            call(&mut w, hero, SET_EVENT_TYPE, &[e.clone(), I(99)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[e]), [I(4)]);
        }

        /// The null event is not written (`JZ` at 0x0065842C) and is pushed back null: its type reads 0, an integer -1.
        #[test]
        fn set_event_type_leaves_the_null_event_null() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, SET_EVENT_TYPE, &[null(), I(7)]);
            assert_eq!(out, [null()]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[out[0].clone()]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[out[0].clone(), I(0)]), [I(-1)]);
        }

        /// A first value that is not an event, or a second that is not an integer, fails the script (-639 at 0x00658408).
        #[test]
        fn set_event_type_fails_on_wrong_arguments() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            for (first, second) in [(I(1), I(2)), (e, Value::Float(2.0))] {
                let script = Arc::new(Script::assemble(
                    "test",
                    vec![
                        Op::Const(second),
                        Op::Const(first),
                        Op::Action {
                            command: SET_EVENT_TYPE,
                            args: 2,
                        },
                        Op::Retn,
                    ],
                ));
                let mut machine = Machine::default();
                machine.caller = hero;
                assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
                assert!(machine.stack().len() <= 2, "no event pushed over the arguments");
            }
        }
    }

    /// `ScriptCommand::SETEVENTCREATOR` (0x00658310, command `SET_EVENT_CREATOR`): the event's +0x24 set to the popped
    /// object on a copy, pushed back; the null event pushed back null, unwritten.
    mod set_event_creator_0x00658310 {
        use super::*;
        use crate::scripting::commands::{
            EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, SET_EVENT_CREATOR, SET_EVENT_INTEGER,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;

        fn held(w: &World, v: &Value) -> EventData {
            match v {
                Value::Engine(Engine { kind: EVENT, id }) => match w.engine(*id) {
                    Some(EngineData::Event(e)) => e.clone(),
                    other => panic!("no event held: {other:?}"),
                },
                v => panic!("an event wanted, {v:?} found"),
            }
        }

        fn null() -> Value {
            Value::Engine(Engine { kind: EVENT, id: 0 })
        }

        /// The creator is the popped object as given (0x00658352), not looked up: an id that is no object is stored.
        #[test]
        fn set_event_creator_stores_the_object_as_given() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_CREATOR, &[e, O(0x12345)])[0].clone();
            assert_eq!(
                call(&mut w, hero, GET_EVENT_CREATOR, std::slice::from_ref(&e)),
                [O(0x12345)]
            );
            assert_eq!(held(&w, &e).creator, 0x12345);
        }

        /// Only the creator changes (the one write at 0x00658352): type, target and lists come back as they were.
        #[test]
        fn set_event_creator_changes_only_the_creator() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(6)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_INTEGER, &[e, I(1), I(8)])[0].clone();
            let before = held(&w, &e);
            let after = call(&mut w, hero, SET_EVENT_CREATOR, &[e, O(0x777)])[0].clone();
            let after = held(&w, &after);
            assert_eq!(after.creator, 0x777);
            assert_eq!(
                EventData {
                    creator: before.creator,
                    ..after
                },
                before
            );
        }

        /// The answer is a copy: the event given keeps its creator (the pop and push copy, 0x0065831F, 0x00658361).
        #[test]
        fn set_event_creator_leaves_the_given_event() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            call(&mut w, hero, SET_EVENT_CREATOR, &[e.clone(), O(0x777)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, &[e]), [O(hero)]);
        }

        /// The null event is not written (`JZ` at 0x0065834C) and is pushed back null: its creator reads -1, an integer -1.
        #[test]
        fn set_event_creator_leaves_the_null_event_null() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, SET_EVENT_CREATOR, &[null(), O(hero)]);
            assert_eq!(out, [null()]);
            assert_eq!(
                call(&mut w, hero, GET_EVENT_CREATOR, &[out[0].clone()]),
                [O(OBJECT_INVALID)]
            );
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[out[0].clone(), I(0)]), [I(-1)]);
        }

        /// A first value that is not an event, or a second that is not an object, fails the script (-639 at 0x00658328).
        #[test]
        fn set_event_creator_fails_on_wrong_arguments() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            for (first, second) in [(I(1), O(hero)), (e, I(1))] {
                let script = Arc::new(Script::assemble(
                    "test",
                    vec![
                        Op::Const(second),
                        Op::Const(first),
                        Op::Action {
                            command: SET_EVENT_CREATOR,
                            args: 2,
                        },
                        Op::Retn,
                    ],
                ));
                let mut machine = Machine::default();
                machine.caller = hero;
                assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
                assert!(machine.stack().len() <= 2, "no event pushed over the arguments");
            }
        }
    }
}
