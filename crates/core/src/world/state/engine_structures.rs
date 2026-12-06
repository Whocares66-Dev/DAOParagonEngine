//! The script machine's engine structures (`CVirtualMachineCommands`' game-defined structures: an event, a location, a
//! command, an effect, an item property, a player), held by value in the cell that holds them. To go to `scripting/`.
//!
//! The exe keeps each as a C++ object the cell points to: a copy of the cell copies the object
//! (`CopyGameDefinedStructure` 0x00674AF0 from `CVirtualMachineStack::CopyValue` 0x00A2D4E0), and the object is freed
//! with its cell (`DestroyGameDefinedStructure` 0x0066DFB0 from `FreeCellValue` 0x00A2F260), the variable, the queued
//! event or the object that holds it. No script command changes a structure in place (each setter makes a new one), so
//! here a structure is shared by its copies ([`std::sync::Arc`], [`crate::scripting::value::Engine`]) and dropped with
//! the last.

use crate::game::commands::CommandData;
use crate::game::commands::Location;
use crate::game::effects::EffectData;
use crate::scripting::events::EventData;

/// What an engine structure is.
#[derive(Clone, Debug, PartialEq)]
pub enum EngineData {
    Event(EventData),
    Location(Location),
    Command(CommandData),
    /// An effect; an item property is one too (`CreateGameDefinedStructure` 0x00652D60 makes a `CGameEffect` for type
    /// 4).
    Effect(EffectData),
    /// A player: the exe's cell holds the `CCPlayer` pointer itself (type 5 is copied as given, 0x00674AF0), here the
    /// handle the variable tables give.
    Player(u64),
}

/// Whether two structures are equal as the script's EQUAL finds them (`CompareGameDefinedStructure` 0x00652CF0, called
/// through the implementer's slot +0x1C at 0x00A30BE0): an event by `CScriptEvent::Equals` (0x0069BBA0: its type,
/// creator, target and data arrays; not its resources or effects); a location by `CScriptLocation::Equals` (0x007ABCB0:
/// its area, orientation and position, each vector exactly, `Vector3::Equals` 0x004D4EB0); a command by
/// `Command::operator==` ([`CommandData::script_equals`]); an effect or an item property by its id (the dword at +0x20
/// of each); a player by itself. Structures of two kinds are not equal.
pub fn structures_equal(a: &EngineData, b: &EngineData) -> bool {
    match (a, b) {
        (EngineData::Event(a), EngineData::Event(b)) => {
            a.kind == b.kind && a.creator == b.creator && a.target == b.target && a.data.script_equals(&b.data)
        }
        (EngineData::Location(a), EngineData::Location(b)) => {
            a.area == b.area && a.vector() == b.vector() && a.position == b.position
        }
        (EngineData::Command(a), EngineData::Command(b)) => a.script_equals(b),
        (EngineData::Effect(a), EngineData::Effect(b)) => a.id == b.id,
        (EngineData::Player(a), EngineData::Player(b)) => a == b,
        _ => false,
    }
}
