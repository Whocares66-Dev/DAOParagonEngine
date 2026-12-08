use crate::gff3;

use super::{byte, float, int, text};

view!(
    /// An entry of a template's `VarTable`: a script variable the object starts with
    /// (`ScriptVariableTable::ReadFromGff3` 0x00704240).
    VarEntry
);

pub(super) fn var_table<'a>(s: &gff3::Struct<'a>) -> Vec<VarEntry<'a>> {
    s.list("VarTable").into_iter().map(VarEntry).collect()
}

/// A variable's type as a template's VarTable numbers it (`ScriptVariableTable::ReadFromGff3`'s switch).
const VAR_INT: u8 = 1;
const VAR_FLOAT: u8 = 2;
const VAR_STRING: u8 = 3;
const VAR_OBJECT: u8 = 4;
const VAR_LOCATION: u8 = 5;
const VAR_PLAYER: u8 = 6;
const VAR_EVENT: u8 = 8;
const VAR_COMMAND: u8 = 9;
const VAR_EFFECT: u8 = 10;
const VAR_ITEM_PROPERTY: u8 = 11;
const VAR_RESOURCE: u8 = 12;

/// A script variable as the exe sets it from a template.
#[derive(Clone, Debug, PartialEq)]
pub enum Variable {
    /// Type 1: Value as an Int, 0 where none.
    Int(i32),
    /// Type 2: Value as a Float, 0.0 where none.
    Float(f32),
    /// Type 3: Value as a String, "" where none.
    String(String),
    /// Type 4: an object variable, always set to OBJECT_INVALID (-1), whatever its Value.
    Object,
    /// Type 12: a resource, its Value as a String (not a ResRef), "" where none.
    Resource(String),
    /// Types 5 (a location), 6 (a player, a Dword), 8 (an event), 9 (a command), 10 (an effect) and 11 (an item
    /// property): values of their own the exe reads from Value, which this reader does not; the game's templates
    /// have none of them.
    Other(u8),
}

fields!(VarEntry<'a> {
    /// Name. The exe takes "".
    name: text("Name") -> String;
    /// Type. The exe takes 0, which sets no variable.
    var_type: byte("Type") -> u8;
});

impl VarEntry<'_> {
    /// The variable as `ScriptVariableTable::ReadFromGff3` (0x00704240) sets it: by its Type, its Value read as that
    /// type asks with the exe's defaults. None for a Type the exe sets nothing for (none, 0, 7, 13 and up).
    pub fn value(&self) -> Option<Variable> {
        let s = &self.0;
        Some(match self.var_type()? {
            VAR_INT => Variable::Int(int(s, "Value").unwrap_or(0)),
            VAR_FLOAT => Variable::Float(float(s, "Value").unwrap_or(0.0)),
            VAR_STRING => Variable::String(text(s, "Value").unwrap_or_default()),
            VAR_OBJECT => Variable::Object,
            VAR_RESOURCE => Variable::Resource(text(s, "Value").unwrap_or_default()),
            kind @ (VAR_LOCATION | VAR_PLAYER | VAR_EVENT | VAR_COMMAND | VAR_EFFECT | VAR_ITEM_PROPERTY) => {
                Variable::Other(kind)
            }
            _ => return None,
        })
    }
}
