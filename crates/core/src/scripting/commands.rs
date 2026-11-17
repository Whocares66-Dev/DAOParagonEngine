//! The engine's script functions (dev/plan.md, workstream 3), by their numbers in script.ldf. The
//! compiler pushes every parameter, the defaults too, so a command's argument count is its
//! declaration's; a call with another count is an error, not a guess.
//!
//! Here so far: printing, conversions, strings, local variables, objects by tag and their
//! fields, `Random`, and events. Each family is added as the scripts in reach call it.

use crate::scripting::commands::names::{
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

mod combat;
mod creature_commands;
pub(crate) mod gui;
mod items;
mod machine;
pub mod names;
pub(crate) mod world;

#[cfg(test)]
mod contract_tests;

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
        .or_else(|| crate::game::commands::script_commands::arity(command))
        .or_else(|| crate::world::game::arity(command))
        .or_else(|| crate::world::creature::arity(command))
        .or_else(|| crate::game::items::script_commands::arity(command))
        .or_else(|| crate::scripting::strings::arity(command))
        .or_else(|| crate::game::effects::functions::arity(command))
        .or_else(|| crate::gui::script_commands::arity(command))
        .or_else(|| crate::world::objects::script_commands::arity(command))
        .or_else(|| crate::game::combat::script_commands::arity(command))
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
    /// anything is popped (`JZ` at 0x0064DD76): those arms' `Err`, in scripting/commands/gui.rs and combat.rs.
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
        if command == IS_PACKAGE_LOADED {
            return self.is_package_loaded(m);
        }
        if command == REQUEST_TARGET {
            return self.request_target(m, args);
        }
        if command == PRINT_TO_LOG_WINDOW {
            return self.print_to_log_window(m, args);
        }
        if command == SEND_GAME_EVENT_RUN_DATABASE {
            return self.send_game_event_run_database(m, args);
        }
        let wanted = arity_of(command).ok_or_else(|| format!("script function {command} is not here yet"))?;
        // More than script.ldf declares only where the exe's handler pops more by the call's count (the
        // shipped scripts were compiled with such parameters: CommandFly's second int, 82 calls).
        if !(wanted..=wanted + crate::game::commands::script_commands::undeclared_arguments(command)).contains(&args) {
            return Err(format!(
                "script function {command} takes {wanted} arguments, given {args}"
            ));
        }
        if crate::game::combat::attack::arity(command).is_some() {
            return self.attack_function(m, command);
        }
        if crate::game::commands::script_commands::arity(command).is_some() {
            return self.command_function(m, command, args);
        }
        if crate::world::game::arity(command).is_some() {
            return self.game_function(m, command);
        }
        if crate::world::creature::arity(command).is_some() {
            return self.creature_function(m, command);
        }
        if crate::game::items::script_commands::arity(command).is_some() {
            return self.item_function(m, command);
        }
        if crate::scripting::strings::arity(command).is_some() {
            return self.string_function(m, command);
        }
        if crate::game::effects::functions::arity(command).is_some() {
            return self.effect_function(m, command);
        }
        if crate::gui::script_commands::arity(command).is_some() {
            return self.interface_function(m, command);
        }
        if crate::world::objects::script_commands::arity(command).is_some() {
            return self.object_function(m, command);
        }
        if crate::game::combat::script_commands::arity(command).is_some() {
            return self.combat_function(m, command);
        }
        if crate::game::party::script_commands::arity(command).is_some() {
            return self.party_function(m, command);
        }
        match command {
            PRINT_INTEGER => self.print_integer(m),
            PRINT_FLOAT => self.print_float(m),
            PRINT_STRING => self.print_string(m),
            PRINT_TO_LOG => self.print_to_log(m),
            PRINT_TO_LOG_AND_FLUSH => self.print_to_log_and_flush(m),
            PRINT_OBJECT => self.print_object(m),
            PRINT_VECTOR => self.print_vector(m),
            PROBE => self.probe(m),
            DEPRECATED_EXECUTE_SCRIPT => self.deprecated_execute_script(m),
            RANDOM => self.random_command(m),
            INT_TO_FLOAT => self.int_to_float(m),
            FLOAT_TO_INT => self.float_to_int(m),
            INT_TO_STRING => self.int_to_string(m),
            STRING_TO_INT => self.string_to_int(m),
            FLOAT_TO_STRING => self.float_to_string(m),
            GET_LOCAL_INT | GET_LOCAL_FLOAT | GET_LOCAL_STRING | GET_LOCAL_OBJECT => self.get_local_int(m, command),
            SET_LOCAL_INT | SET_LOCAL_FLOAT | SET_LOCAL_STRING | SET_LOCAL_OBJECT => self.set_local_int(m, command),
            GET_STRING_LENGTH => self.get_string_length(m),
            GET_OBJECT_ACTIVE => self.get_object_active(m),
            IS_OBJECT_VALID => self.is_object_valid(m),
            GET_OBJECT_TYPE => self.get_object_type(m),
            GET_RES_REF | GET_TAG => self.get_res_ref(m, command),
            GET_OBJECT_BY_TAG => self.get_object_by_tag(m),
            GET_AREA => self.get_area(m),
            GET_MODULE => self.get_module(m),
            GET_LOCAL_EVENT => self.get_local_event(m),
            SET_LOCAL_EVENT => self.set_local_event(m),
            SIGNAL_EVENT => self.signal_event(m),
            EVENT_COMMAND => self.event(m),
            IS_EVENT_VALID => self.is_event_valid(m),
            GET_CURRENT_EVENT => self.get_current_event(m),
            GET_EVENT_CREATOR | GET_EVENT_TYPE | GET_EVENT_TARGET => self.get_event_creator(m, command),
            SET_EVENT_CREATOR => self.set_event_creator(m),
            SET_EVENT_TYPE => self.set_event_type(m),
            GET_EVENT_INTEGER | GET_EVENT_FLOAT | GET_EVENT_OBJECT | GET_EVENT_STRING => {
                self.get_event_integer(m, command)
            }
            SET_EVENT_INTEGER | SET_EVENT_FLOAT | SET_EVENT_OBJECT | SET_EVENT_STRING => {
                self.set_event_integer(m, command)
            }
            HANDLE_EVENT => self.handle_event_command(m),
            DELAY_EVENT => self.delay_event(m),
            _ => unreachable!("arity() lists only these"),
        }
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
    use crate::scripting::commands::machine::tests_support::tests::{
        Table, execute_then_print, get_event_float, handle_then_print, set_event_float, set_event_string, table,
        with_objects, with_strings,
    };
    use crate::scripting::commands::names::CHAR_GEN_CLEAR_ABILITY_LIST;
    use crate::scripting::commands::names::{
        ADD_COMMAND, COMMAND_MOVE_TO_LOCATION, COMMAND_WAIT, GET_ATTACK_TARGET, GET_CURRENT_EVENT, GET_EVENT_INTEGER,
        INT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::events::dispatch;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Engine;
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};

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

    #[test]
    fn conversions() {
        assert_eq!(leading_int("  -42abc"), -42);
        assert_eq!(leading_int("x"), 0);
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
        use crate::scripting::commands::names::{
            COMMAND_DEATH_BLOW, GET_ABILITY_LIST, GET_COMMAND_OBJECT, GET_CREATURES_IN_MELEE_RING,
            GET_ITEMS_IN_INVENTORY, GET_NEAREST_OBJECT_TO_LOCATION, GET_OBJECTS_IN_AREA, GET_TEAM,
            LOCATION as LOCATION_COMMAND, SET_COMMAND_OBJECT, VECTOR,
        };
        use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
        use crate::scripting::{
            commands::Functions,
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

    mod script_commands_scr6 {
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::{
            ADD_TO_PARTY, DISPLAY_PORTRAIT_MESSAGE, DO_AREA_TRANSITION, EFFECT_AREA_OF_EFFECT, GET_PLOT_GUID,
            SAVE_GAME_POST_CAMPAIGN, SET_DEATH_HINT, SET_LOAD_HINT, SET_OBJECT_ACTIVE, SET_PARTY_LEADER,
        };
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
                let strref = column_hash == crate::gui::script_commands::STRREF_HASH as i32;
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

    /// ExecuteCommand (0x0064DD6F-0x0064DD87): a number whose handler slot is empty (649, 650, 729) answers -642 before
    /// anything is popped, and a script that calls one fails.
    #[test]
    fn execute_command_0x0064dd60_empty_slot_answers_642_unpopped() {
        use crate::scripting::commands::names::{GET_MAP_PATCH_STATE, SET_DEAD, SET_MAP_PATCH_STATE};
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
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::machine::tests_support::script_command_tests::{
        Declared, event_of, float_of, float_to_int, get_event_integer, int_to_string, kept_event, run_action,
        run_command, set_event_integer, text,
    };
    use crate::scripting::commands::names::{
        ANGLE_TO_VECTOR, FEET_TO_METERS, GET_AUTO_LEVEL_UP, GET_COMMAND_TYPE, GET_FACING_FROM_LOCATION,
        GET_LOCAL_COMMAND, GET_LOCAL_LOCATION, POW, READ_INI_ENTRY, SET_AUTO_LEVEL_UP, SET_LOCAL_PLAYER,
        STRING_TO_FLOAT, VECTOR_TO_STRING, YARDS_TO_METERS,
    };
    use crate::scripting::machine::{Machine, Op, Script};

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;
    use crate::world::World;
    use crate::world::game::Data;
    use std::sync::Arc;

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

    /// `ScriptCommand::POW` (0x0064EF00): a zero base and an exponent that is not >= 0 (a NaN too: `FCOM`/`TEST AH,1` at
    /// 0x0064EF4D counts unordered as less) answer 0.0.
    #[test]
    fn pow_0x0064ef00_zero_base_with_a_nan_exponent_is_zero() {
        // The base is popped first, so it is pushed last.
        assert_eq!(float_of(POW, vec![Value::Float(f32::NAN), Value::Float(0.0)], 2), 0.0);
        assert_eq!(float_of(POW, vec![Value::Float(-1.0), Value::Float(0.0)], 2), 0.0);
        assert_eq!(float_of(POW, vec![Value::Float(3.0), Value::Float(2.0)], 2), 8.0);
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
}
