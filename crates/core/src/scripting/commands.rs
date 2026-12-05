//! The engine's script functions (dev/plan.md, workstream 3), by their numbers in script.ldf. A call hands its handler
//! the command's number and the instruction's argument count and checks neither
//! (`CVirtualMachineCommands::ExecuteCommand` 0x0064DD60): a handler pops what its own code pops, and one with an
//! optional last argument pops it under its own test of the count.
//!
//! Here so far: printing, conversions, strings, local variables, objects by tag and their
//! fields, `Random`, and events. Each family is added as the scripts in reach call it.

use std::sync::Arc;

use crate::game::Game;
use crate::scripting::delivery;
use crate::scripting::events;
use crate::scripting::events::{EventData, run_event};
use crate::scripting::machine::{Host, Machine};
use crate::scripting::strings;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

mod combat;
mod creature_commands;
pub(crate) mod effects;
pub(crate) mod gui;
pub(crate) mod items;
mod machine;
pub mod names;
pub(crate) mod party;
pub(crate) mod table;
pub(crate) mod world;

/// The type byte of an event's handle: ENGINE_STRUCTURE_0 (script.ldf), 0x10 and up as NWN's.
const EVENT: u8 = 0x10;

/// `bNoPermDeath` of the script's `CreateObject` when none is wanted: its handler (0x00669550) keeps only a non-zero one.
pub const NO_PERM_DEATH_CLEAR: i32 = 0;

/// The script functions for one script run on behalf of the machine's caller (`OBJECT_SELF`): the [`Game`] it runs in,
/// and what belongs to the call alone, the event it handles. The runner makes one ([`crate::scripting::delivery`]).
///
/// [`Game`]: crate::game::Game
pub struct Functions<'a> {
    /// The world, the tables, the scripts and the print log ([`crate::game`]).
    pub game: Game<'a>,
    /// The event the script is handling (`GetCurrentEvent`).
    pub event: Option<EventData>,
}

/// The commands `ScriptCommand::GetObjectProperty` (0x00668A20) serves, registered by `InitializeCommands` (0x00675210):
/// one handler that pops for them all ([`Functions::pop_object_property`]) and then switches on the number.
pub(crate) const OBJECT_PROPERTY_GETTERS: [u16; 19] = [
    names::GET_OBJECT_ACTIVE,
    names::GET_WEAPONS_UNSHEATHED_STATUS,
    names::IS_PERCEIVING_HOSTILES,
    names::IS_PARTY_PERCEIVING_HOSTILES,
    names::GET_ITEM_ABILITY_ID,
    names::GET_EFFECTS_FLAGS,
    names::IS_ITEM_DROPPABLE,
    names::HAS_DEATH_EFFECT,
    names::GET_AOE_FLAGS,
    names::GET_WEAPON_STYLE,
    names::GET_ITEM_UNIQUE,
    names::GET_TRAP_DETECTION_DIFFICULTY,
    names::GET_TRAP_DISARM_DIFFICULTY,
    names::GET_ABILITY_COUNT,
    names::IS_ITEM_STEALABLE,
    names::GET_ITEM_DAMAGED,
    names::GET_OBJECT_INTERACTIVE,
    names::GET_STEALTH_ENABLED,
    names::GET_CREATURE_CAN_BE_TRACKED,
];

/// The commands `ScriptCommand::SetObjectProperty` (0x0066BE50) serves: one handler that pops for them all
/// ([`Functions::pop_object_property_value`]) and then switches on the number.
pub(crate) const OBJECT_PROPERTY_SETTERS: [u16; 15] = [
    names::SET_ITEM_DROPPABLE,
    names::SET_QUICKSLOT_BAR,
    names::LOCK_QUICKSLOT_BAR,
    names::CLEAR_CREATURE_PROPERTIES,
    names::SET_AOE_FLAGS,
    names::SET_CREATURE_IS_STATUE,
    names::SET_CREATURE_IS_GHOST,
    names::SET_ITEM_DAMAGED,
    names::SET_OBJECT_INTERACTIVE,
    names::SET_BODYBAG_DECAY_DELAY,
    names::SET_STEALTH_ENABLED,
    names::SET_CREATURE_CAN_BE_TRACKED,
    names::SET_LOOK_AT_ENABLED,
    names::SET_CAN_USE_ITEM,
    names::SET_PHYSICS_CONTROLLER,
];

impl<'a> Functions<'a> {
    /// The pops of `ScriptCommand::GetObjectProperty` (0x00668A20), made once before its switch for every command it
    /// serves ([`OBJECT_PROPERTY_GETTERS`]): the object; an integer for more than 1 argument and another for more than
    /// 2, each -1 where the call is shorter.
    pub(crate) fn pop_object_property(m: &mut Machine, args: u8) -> Result<(u32, i32, i32), String> {
        let object = m.pop_object()?;
        let first = if args > 1 { m.pop_int()? } else { -1 };
        let second = if args > 2 { m.pop_int()? } else { -1 };
        Ok((object, first, second))
    }

    /// The pops of `ScriptCommand::SetObjectProperty` (0x0066BE50), made once before its switch for every command it
    /// serves ([`OBJECT_PROPERTY_SETTERS`]): the object, and the value for more than 1 argument, 0 where the call is
    /// shorter.
    pub(crate) fn pop_object_property_value(m: &mut Machine, args: u8) -> Result<(u32, i32), String> {
        let object = m.pop_object()?;
        let value = if args > 1 { m.pop_int()? } else { 0 };
        Ok((object, value))
    }

    /// The script functions over `game`, handling no event yet.
    pub fn new(game: Game<'a>) -> Self {
        Self { game, event: None }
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
            .game
            .scripts
            .as_deref_mut()
            .ok_or("HandleEvent with no scripts to run")?;
        let Some(script) = scripts.load(name) else {
            self.game
                .print(format!("no script {name} for event {} of {caller}", e.kind));
            return Ok(());
        };
        let result = delivery::nested(&mut self.game, None, |inner| run_event(inner, &script, caller, e));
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
        // No machine in this call's hands: the world's own makes the delivery, inside this call ([`World::deliver_now`]).
        if self.game.scripts.is_none() {
            self.game.world.deliver_now(object, e, own.map(str::to_owned));
            return Ok(());
        }
        if let Some(receiver) = self.game.world.get(object)
            && matches!(receiver.kind, ObjectType::Area | ObjectType::Module)
            && let Some(state) = self.game.world.script_state(object)
        {
            let name = state.script.clone();
            return self.hand_on(object, e, &name);
        }
        let name = events::event_script(self.game.world, self.game.tables, object, e.kind, own);
        self.deliver(object, e, &name)
    }

    /// `CCObject::RunEventScript` (0x00698960) as the orders call it: `Orders::OrderReceived` (0x007F6370), `Orders::UseObject`'s
    /// PLACEABLE_ONCLICK (0x007F6550) and `QueueCommand`'s PLAYER_COMMAND_ADDED (0x0073CD10) run their event at once on the
    /// object's script ([`Self::run_on_object`]), a failure logged.
    pub fn run_event_script(&mut self, object: u32, e: EventData) {
        self.run_event_script_with(object, e, None);
    }

    /// [`Self::run_event_script`] for an event that carries its own script (`own`, the event's +0x2C; none or empty for
    /// none), as `AIMaster::DeliverNow` (0x0064AD80) hands it on: the script run in place of the object's own. The
    /// delivery is made inside this call: by this call's machine as a nested run where it has one (a script command's
    /// handler), else by the world's installed one ([`World::deliver_now`](crate::world::World::deliver_now)).
    pub fn run_event_script_with(&mut self, object: u32, e: EventData, own: Option<&str>) {
        let own = own.filter(|s| !s.is_empty());
        // An object with no event handler (the party, a world map, a pin: `AIMaster::ProcessEvent` 0x0064A8C0 finds no
        // `CCObject` behind it nor an area or module type, 0x0064A95C..0x0064A9BF) has the event freed, nothing run.
        if self.game.world.get(object).is_some_and(|o| !o.kind.has_script_state()) {
            return;
        }
        let kind = e.kind;
        if let Err(error) = self.run_on_object_with(object, e, own) {
            self.game.print(format!("event {kind} on {object}: {error}"));
        }
    }

    /// An event delivered at once to an object with a script, as the engine's 0x006985F0 does
    /// (DAOLib dev/script_commands/events.md): nothing for an object not there, a type it has
    /// switched off (`EnablevEvent`) or no script; the target set to the object where the event
    /// names none; the script run; then each listener of the object's events of the type told, as
    /// `events::dispatch` tells them.
    pub(crate) fn deliver(&mut self, object: u32, mut e: EventData, name: &str) -> Result<(), String> {
        if self.game.world.get(object).is_none() || events::gated(self.game.world, object, e.kind) || name.is_empty() {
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
        while let Some(listener) = events::next_listener(self.game.world, object, kind, &mut next) {
            let mut e = EventData::new(crate::scripting::events::LISTENER);
            e.creator = object;
            heard = heard.and(match self.game.world.get(listener).map(|o| o.kind) {
                Some(ObjectType::Area | ObjectType::Module) => {
                    let name = self
                        .game
                        .world
                        .script_state(listener)
                        .map(|o| o.script.clone())
                        .unwrap_or_default();
                    self.handle_event(listener, e, &name)
                }
                _ => {
                    let name = events::event_script(self.game.world, self.game.tables, listener, e.kind, None);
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
        match self.game.world.get(object).map(|o| o.kind) {
            None => Ok(()),
            Some(ObjectType::Area | ObjectType::Module) => self.handle_event(object, e, name),
            Some(kind) if !kind.has_script_state() => Ok(()),
            Some(_) => self.deliver(object, e, name),
        }
    }

    pub(crate) fn event_value(&mut self, event: EventData) -> Value {
        let id = EngineData::Event(event);
        Value::Engine(Engine::new(EVENT, id))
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
            Value::Engine(Engine { kind: EVENT, data: id }) => Ok(match id.as_deref() {
                Some(EngineData::Event(e)) => Some(e.clone()),
                _ => None,
            }),
            v => Err(format!("an event wanted, {v:?} found")),
        }
    }

    /// From 0 to 1 (`RandomFloat`, its own stream: random.rs).
    pub(crate) fn random_unit(&mut self) -> f32 {
        self.game.world.random.unit()
    }

    /// `Random`'s next number below `below`, from the world's generator: kept on the
    /// world, not on the functions, so each script run goes on from where the last left it.
    pub(crate) fn random(&mut self, below: i32) -> i32 {
        self.game.world.random_below(below)
    }
}

/// The id an event's object list is grown with: `CDataArrays::SetObject` (0x00A5B950) grows the `vector<unsigned int>` by
/// `resize(index + 1)` (0x0063D330, called at 0x00A5B9CF), which value-initialises the new slots to 0, not OBJECT_INVALID.
pub const EVENT_OBJECT_FILL: u32 = 0;

/// AddCommand's behaviour when the call carries none: the handler's local starts at -1 (0x0066E165 path).
pub(crate) const BEHAVIOUR_UNSET: i32 = -1;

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

/// Whether a script function is answered here as the exe answers it: its slot of the table ([`table::HANDLERS`]) holds
/// a handler, or it is one of the declared numbers whose slot the exe leaves null ([`table::NULL_SLOTS`]), which
/// `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60) answers with -642 and [`Host::call`] with its `Err`. A number
/// whose handler is not ported is not here.
pub fn is_here(command: u16) -> bool {
    table::HANDLERS.get(usize::from(command)).is_some_and(Option::is_some) || table::NULL_SLOTS.contains(&command)
}

/// GetTeam's default object type number, the creature's (0x0066E5D6 keeps 6): floor(log2(mask)) + 1 of OBJECT_TYPE_CREATURE.
pub(crate) const GET_TEAM_DEFAULT_TYPE: i32 = 6;

/// The argument count from which its handler 0x00665B20 pops the script name (`00665bbd CMP argc,5 / JL`, 5).
pub(crate) const PLOT_ACTION_COOLDOWN_SCRIPT_ARGS: u8 = 5;

/// The argument count from which `ScriptCommand::SHOWSTARTMENU` 0x0066A5A0 pops bShowCredits (`0066a5cf CMP argc,0 /
/// 0066a5dc JLE`: more than 0, so 1).
pub(crate) const SHOW_START_MENU_CREDITS_ARGS: u8 = 1;

impl Host for Functions<'_> {
    /// `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60): the command's handler, taken from the table by the
    /// command's number ([`table::HANDLERS`], the exe's table of pointers at this+0xC), run with the call's argument
    /// count (CALL EDX at 0x0064DD81), its answer the script's. Neither the count nor a cell's type is looked at before
    /// the handler. A number whose slot is empty answers -642 before anything is popped (`JZ` at 0x0064DD76), and so
    /// does a number at or past the table's bound (`CMP EDX,0x35F / JGE` at 0x0064DD64): an `Err` here.
    fn call(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match table::HANDLERS.get(usize::from(command)).copied().flatten() {
            Some(handler) => handler(self, m, command, args),
            None => Err(format!(
                "script function {command} has no handler (-642): the script aborts"
            )),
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
    strings::wcstol(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::machine::tests_support::tests::Table;
    use crate::scripting::commands::names::CHAR_GEN_CLEAR_ABILITY_LIST;
    use crate::scripting::commands::names::{ADD_COMMAND, COMMAND_MOVE_TO_LOCATION, COMMAND_WAIT, GET_ATTACK_TARGET};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Engine;
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::world::World;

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
        world.start_next(hurlock, &crate::game::NoTables);
        assert_eq!(call(&mut world, area, 522, &[O(hurlock)]), [O(OBJECT_INVALID)]);
        world.complete(hurlock, 1);
        world.advance_step();
        world.add_command(hurlock, attack(archer));
        world.start_next(hurlock, &crate::game::NoTables);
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
        crate::test_support::creature_data_mut(world.get_mut(c).unwrap())
            .combat
            .set_attack_target(Some(foe));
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
        let chest = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let item = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for o in [chest, item, a] {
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
        world.put_in_area(hero, area);
        crate::ai::ai_level::update_all_ai_levels(&mut world);
        let target = |w: &mut World| call(w, area, 522, &[O(mage)]);
        let chosen = |w: &mut World, t: u32| {
            let t = Some(t).filter(|&t| w.get(t).is_some());
            crate::test_support::creature_data_mut(w.get_mut(mage).unwrap())
                .combat
                .ability_target_chosen(mage, t);
        };
        let ended = |w: &mut World| {
            let in_party = crate::game::creature_update::party_byte(w, mage);
            crate::test_support::creature_data_mut(w.get_mut(mage).unwrap())
                .combat
                .ability_ended(in_party);
        };
        // A cast replaces the target; a self-cast keeps it; a ground-target cast (no object) puts none.
        chosen(&mut world, foe);
        assert_eq!(target(&mut world), [O(foe)]);
        chosen(&mut world, mage);
        assert_eq!(target(&mut world), [O(foe)]);
        chosen(&mut world, ally);
        assert_eq!(target(&mut world), [O(ally)]);
        chosen(&mut world, OBJECT_INVALID);
        assert_eq!(target(&mut world), [O(OBJECT_INVALID)]);
        // A target gone or dead is cleared at the next update, not before.
        chosen(&mut world, foe);
        crate::game::combat::combat_data::clear_targets_if_gone(&mut world);
        assert_eq!(target(&mut world), [O(foe)]);
        world.set_dead_for_test(foe, true);
        crate::game::combat::combat_data::clear_targets_if_gone(&mut world);
        assert_eq!(target(&mut world), [O(OBJECT_INVALID)]);
        // The cast's end clears it for a party member out of combat, not in combat, not for a creature outside the party.
        chosen(&mut world, ally);
        ended(&mut world);
        assert_eq!(target(&mut world), [O(ally)], "not in the party");
        crate::game::party::membership::set_follower_state(&mut world, mage, 1);
        // The party byte (+0xC95) the end reads is the update's: made at the mage's next update.
        crate::game::creature_update::raise_update_events(&mut world, 0.0);
        call(&mut world, area, 525, &[O(mage), I(1)]);
        ended(&mut world);
        assert_eq!(target(&mut world), [O(ally)], "in combat");
        call(&mut world, area, 525, &[O(mage), I(0)]);
        chosen(&mut world, ally);
        ended(&mut world);
        assert_eq!(target(&mut world), [O(OBJECT_INVALID)]);
        // The party's attack order's write is gui/explore_actions.rs's test.
    }

    /// A CommandMoveToLocation made by the script function (559), with bDeactivateAtEnd or not.
    fn move_to(world: &mut World, deactivate: bool) -> crate::game::commands::CommandData {
        use crate::game::commands::Location;
        let at = EngineData::Location(Location::default());
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(deactivate.into())),
                Op::Const(Value::Int(1)),
                Op::Const(Value::Engine(Engine::new(crate::game::commands::LOCATION, at))),
                Op::Action {
                    command: COMMAND_MOVE_TO_LOCATION,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(world))
            .unwrap();
        let Some(Value::Engine(Engine { data: id, .. })) = machine.stack().last().cloned() else {
            panic!("no command made");
        };
        match id.as_deref() {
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
        world.start_next(walker, &crate::game::NoTables);
        assert!(active(&mut world, walker));
        world.complete(walker, SUCCESSFUL);
        world.advance_step();
        assert!(world.activity(walker).unwrap().active);
        // Arrival, a failure (-4, no path) and a clear each deactivate.
        for end in [SUCCESSFUL, -4, CLEARED] {
            let c = world.add(ObjectType::Creature, "gossip", "", area, Vec3::ZERO);
            world.add_command(c, leaving.clone());
            world.add_command(c, plain.clone());
            world.start_next(c, &crate::game::NoTables);
            // Inactive to the scripts while it walks, though still in the world.
            assert!(!active(&mut world, c), "{end}");
            assert!(world.activity(c).unwrap().active);
            if end == CLEARED {
                crate::game::combat::tests::call(&mut world, c, 540, &[Value::Object(c)]);
            } else {
                world.complete(c, end);
                world.advance_step();
            }
            let a = world.activity(c).unwrap();
            assert!(!a.active && !a.deactivating, "{end}");
            let o = world.get(c).unwrap();
            assert!(
                world.orders(c).unwrap().commands.is_empty() && world.orders(c).unwrap().current.is_none(),
                "{end}"
            );
            assert_eq!(
                world.orders(c).unwrap().previous.as_ref().map(|p| p.kind),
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
        crate::game::party::membership::set_follower_state(&mut world, member, 1);
        world.add_command(member, leaving.clone());
        world.start_next(member, &crate::game::NoTables);
        assert!(!active(&mut world, member));
        world.complete(member, SUCCESSFUL);
        world.advance_step();
        assert!(active(&mut world, member));
        let chest = world.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
        world.add_command(chest, leaving);
        assert!(world.start_next(chest, &crate::game::NoTables).is_none());
        world.advance_step();
        let a = world.activity(chest).unwrap();
        assert!(a.active && !a.deactivating);
        let o = world.get(chest).unwrap();
        assert_eq!(
            world.orders(chest).unwrap().previous.as_ref().map(|p| p.kind),
            Some(crate::game::commands::MOVE_TO_LOCATION)
        );
        let completions: Vec<Vec<i32>> = std::iter::from_fn(|| world.next_given())
            .filter(|q| q.event.kind == crate::game::commands::COMMAND_COMPLETE && q.event.target == chest)
            .map(|q| q.event.data.ints().to_vec())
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
        world.script_state_mut(gossip).unwrap().script = "wait_more".into();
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
        let scripts = Table([("wait_more".to_owned(), Arc::new(wait_more))].into_iter().collect());
        crate::test_support::install_scripts(&mut world, scripts, None);
        world.add_command(gossip, leaving.clone());
        world.start_next(gossip, &crate::game::NoTables);
        world.complete(gossip, SUCCESSFUL);
        world.step += 1;
        crate::scripting::events::end_finished_commands(&mut world);
        assert!(world.idle(gossip));
        // Once only: its next COMPLETE's handler keeps what it queues (made active again, as only an active object steps:
        // StepCommands' head tests its byte +0x2C5).
        world.activity_mut(gossip).unwrap().active = true;
        let plain = move_to(&mut world, false);
        world.add_command(gossip, plain);
        world.start_next(gossip, &crate::game::NoTables);
        world.complete(gossip, SUCCESSFUL);
        world.step += 1;
        crate::scripting::events::end_finished_commands(&mut world);
        assert_eq!(world.orders(gossip).unwrap().commands.len(), 1);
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
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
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
                w.change_team(c, TEAM);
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
                    .run(
                        &Arc::new(Script::assemble("test", ops)),
                        &mut crate::scripting::delivery::functions(&mut w),
                    )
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
            w.get_mut(a)
                .unwrap()
                .abilities
                .give(crate::game::abilities::held::AbilityType::Talent, 10);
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
        use crate::scripting::commands::names::{
            ADD_TO_PARTY, DISPLAY_PORTRAIT_MESSAGE, DO_AREA_TRANSITION, EFFECT_AREA_OF_EFFECT, SAVE_GAME_POST_CAMPAIGN,
            SET_DEATH_HINT, SET_LOAD_HINT, SET_OBJECT_ACTIVE, SET_PARTY_LEADER,
        };
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::Value;
        use crate::world::World;
        use crate::world::game::Data;
        use crate::world::state::engine_structures::EngineData;
        use std::sync::Arc;

        fn string(text: &str) -> Value {
            Value::String(Arc::from(text))
        }

        /// A host with a few hint table rows.
        struct Host;

        impl Data for Host {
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
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&Host);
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
            assert!(w.transition_asked().is_none());
            let stack = crate::test_support::call(&mut w, hero, DO_AREA_TRANSITION, &[string("A"), string("start")]);
            assert_eq!(stack, [Value::Int(1)]);
            assert_eq!(w.transition_asked(), Some(("A".into(), "start".into())));
            assert_eq!(w.transition_caller(), hero);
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
            let calls = w.told::<crate::gui::views::Invoke>();
            let call = &calls[0];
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
            w.activity_mut(c).unwrap().active = true;
            crate::test_support::call(
                &mut w,
                hero,
                SET_OBJECT_ACTIVE,
                &[Value::Object(c), Value::Int(0), Value::Int(5), Value::Int(0)],
            );
            let a = w.activity(c).unwrap();
            assert!(a.deactivating && a.active);
            let o = w.get(c).unwrap();
            assert!(!o.interaction.interactive);
            assert_eq!(
                w.orders(c).unwrap().commands.front().map(|x| x.kind),
                Some(crate::game::commands::PLAY_ANIMATION)
            );
            assert!(!a.is_active());
            let d = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
            w.activity_mut(d).unwrap().active = true;
            crate::test_support::call(
                &mut w,
                hero,
                SET_OBJECT_ACTIVE,
                &[Value::Object(d), Value::Int(0), Value::Int(0), Value::Int(0)],
            );
            assert!(!w.activity(d).unwrap().active);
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
            let Some(EngineData::Effect(effect)) = e.data.as_deref() else {
                panic!("no effect")
            };
            assert_eq!(effect.script.strings(), ["my_script"]);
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
            assert_eq!(crate::game::party::membership::members(&w), [hero, a, b]);
            crate::test_support::call(&mut w, hero, SET_PARTY_LEADER, &[Value::Object(a)]);
            crate::test_support::call(&mut w, hero, SET_PARTY_LEADER, &[Value::Object(b)]);
            // A stays where B's move left it, second: the order is stored, not rebuilt from the leader.
            assert_eq!(crate::game::party::membership::members(&w), [b, a, hero]);
        }
    }
}

/// Script commands as a script runs them, through the machine and the host's `Data`: the ini reader, the locals, the log
/// and the maths and string commands.
#[cfg(test)]
mod script_command_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::machine::tests_support::script_command_tests::{Declared, run_command, text};
    use crate::scripting::commands::names::{
        GET_AUTO_LEVEL_UP, GET_COMMAND_TYPE, GET_FACING_FROM_LOCATION, GET_LOCAL_COMMAND, GET_LOCAL_LOCATION,
        READ_INI_ENTRY, SET_AUTO_LEVEL_UP, SET_LOCAL_PLAYER,
    };
    use crate::scripting::machine::{Machine, Op, Script};

    use crate::scripting::value::Value;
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
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.tables = Some(&Ini);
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
            world.place(hero).unwrap().area,
            Vec3::ZERO,
        );
        assert_eq!(set_and_get(&mut world, other), [Value::Int(0)]);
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
            machine
                .run(&script, &mut crate::scripting::delivery::functions(w))
                .unwrap();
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
        let before = Value::Engine(Engine::null(0x15));
        let given = Value::Engine(Engine::player(9));
        for o in [hero, party] {
            w.script_state_mut(o)
                .unwrap()
                .locals
                .players
                .insert("P".into(), before.clone());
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
            let mut functions = crate::scripting::delivery::functions(&mut w);
            functions.game.tables = Some(&Declared);
            machine.run(&script, &mut functions).unwrap();
        }
        assert_eq!(w.script_state(hero).unwrap().locals.players.get("P"), Some(&given));
        assert_eq!(w.script_state(party).unwrap().locals.players.get("P"), Some(&before));
        assert!(!w.script_state(hero).unwrap().locals.players.contains_key("UNDECLARED"));
    }
}
