//! An object's script variables as a save keeps them: the `ScriptVarTable` (17000), a generic list whose elements'
//! templates say each variable's type.
//!
//! | Template | Value (17003) |
//! |---|---|
//! | `SVI1` | an int (S32) |
//! | `SVF1` | a float |
//! | `SVS1` | a string |
//! | `SVO1` | an object's id |
//! | `SVR1` | a resource's name (a string) |
//!
//! Each element has its name in 17001. An element of another template is not a variable and is left out (DAOLib
//! `Savegame.cpp`, `Variables`). A value the element lacks is its type's zero, as DAOLib reads it.

use super::fields;
use super::labels as l;
use crate::gff4::Struct;

/// A script variable's value, by its element's template.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum VarValue {
    Int(i32),
    Float(f32),
    Text(String),
    Object(u32),
    Resource(String),
}

/// A script variable: its name and its value.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Var {
    pub name: String,
    pub value: VarValue,
}

/// The struct's variables in the list's order.
pub(super) fn read(s: &Struct<'_>) -> Vec<Var> {
    s.structs(l::SCRIPT_VAR_TABLE).iter().filter_map(var).collect()
}

fn var(v: &Struct<'_>) -> Option<Var> {
    let value = match v.label() {
        "SVI1" => VarValue::Int(fields::int(v, l::SCRIPT_VAR_TABLE_VALUE).unwrap_or(0)),
        "SVF1" => VarValue::Float(fields::float(v, l::SCRIPT_VAR_TABLE_VALUE).unwrap_or(0.0)),
        "SVS1" => VarValue::Text(fields::text(v, l::SCRIPT_VAR_TABLE_VALUE).unwrap_or_default()),
        // An object variable that names none holds -1, the engine's no-object id (DAOLib `ObjectId`'s default).
        "SVO1" => VarValue::Object(fields::dword(v, l::SCRIPT_VAR_TABLE_VALUE).unwrap_or(super::NO_OBJECT)),
        "SVR1" => VarValue::Resource(fields::text(v, l::SCRIPT_VAR_TABLE_VALUE).unwrap_or_default()),
        _ => return None,
    };
    Some(Var {
        name: fields::text(v, l::SCRIPT_VAR_TABLE_NAME).unwrap_or_default(),
        value,
    })
}
