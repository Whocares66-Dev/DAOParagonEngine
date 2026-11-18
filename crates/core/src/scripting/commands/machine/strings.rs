//! The string script commands' handlers (the conversions to and from strings, the substring commands, PrintResource), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{STRING_LEFT, STRING_UPPER_CASE};
use crate::scripting::machine::Machine;
use crate::scripting::strings::{
    STRINGS, find_sub_string, insert_string, msvc_fixed, string_left, string_right, sub_string, text, wcstod_f32,
    wcstol,
};
use crate::scripting::value::{OBJECT_INVALID, Value};

impl Functions<'_> {
    // StringToFloat 0x0064F7C0: handler (DAOLib dev/script_commands)
    pub(crate) fn string_to_float(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        m.push(Value::Float(wcstod_f32(&s)));
        Ok(())
    }

    pub(crate) fn object_to_string(&mut self, m: &mut Machine) -> Result<(), String> {
        // ObjectToString 0x0064F890: "%d" of the raw id, the object not looked up (OBJECT_INVALID is -1).
        let o = m.pop_object()?;
        m.push(text(if o == OBJECT_INVALID { -1 } else { o as i32 }.to_string()));
        Ok(())
    }

    pub(crate) fn vector_to_string(&mut self, m: &mut Machine) -> Result<(), String> {
        // VectorToString 0x0064F9D0: "%f %f %f", six decimals each.
        let v = m.pop_vector()?;
        // "%f %f %f" of the three floats widened to double, the CRT's %f (`msvc_fixed`).
        let [x, y, z] = v.to_array().map(msvc_fixed); // 0x0064FA6F
        m.push(text(format!("{x} {y} {z}")));
        Ok(())
    }

    pub(crate) fn string_to_vector(&mut self, m: &mut Machine) -> Result<(), String> {
        // StringToVector 0x0064FAD0 always pushes (0, 0, 0): the exe's handler formats into the popped string with
        // printf where it meant scanf, and pushes its untouched zero vector (DAOLib conversions.md). Kept.
        m.pop_string()?;
        m.push_vector(Vec3::ZERO);
        Ok(())
    }

    pub(crate) fn ec_split_string(&mut self, m: &mut Machine) -> Result<(), String> {
        // ECSplitString (COMMAND_SPLITSTRING 0x00672EA0): pops the string and splits it at ',' (the delimiter at
        // 0x00AE8300) with ECString::Split 0x004C4C20, which keeps no empty piece, into a vector that is then never
        // used: the array pushed is built from a fresh empty vector, so vanilla answers an empty string[] whatever
        // the string. Kept (no shipped script calls it).
        m.pop_string()?;
        m.push(Value::array(STRINGS, Vec::new()));
        Ok(())
    }

    // IntToHexString 0x0064FBC0: handler (DAOLib dev/script_commands)
    pub(crate) fn int_to_hex_string(&mut self, m: &mut Machine) -> Result<(), String> {
        let i = m.pop_int()?;
        m.push(text(format!("0x{:08x}", i as u32)));
        Ok(())
    }

    pub(crate) fn hex_string_to_int(&mut self, m: &mut Machine) -> Result<(), String> {
        // HexStringToInt shares StringToInt's handler (0x0064F510): wcstol with base 0, so a string
        // without "0x" is read as decimal.
        let s = m.pop_string()?;
        m.push(Value::Int(wcstol(&s)));
        Ok(())
    }

    pub(crate) fn char_to_int(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        // CharToInt 0x006692A0: the first UTF-16 unit, zero-extended (0 for the empty string).
        m.push(Value::Int(s.encode_utf16().next().map_or(0, i32::from)));
        Ok(())
    }

    pub(crate) fn int_to_char(&mut self, m: &mut Machine) -> Result<(), String> {
        let i = m.pop_int()?;
        // IntToChar 0x0064FCA0: the DECIMAL text of the int's low byte, sign-extended ("%ld" of a char), not a
        // character: IntToChar(65) is "65", (200) is "-56".
        m.push(text((i as i8).to_string()));
        Ok(())
    }

    // StringUpperCase 0x0064FE30, StringLowerCase 0x0064FF30: handler (DAOLib dev/script_commands)
    /// The handler of `STRING_UPPER_CASE | STRING_LOWER_CASE`.
    pub(crate) fn string_upper_case(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // ForScript_StringUpperCase (0x004C38E0) and LowerCase (0x004C3A50): the ASCII letters only, unit by
        // unit; no locale (strings.md).
        let s = m.pop_string()?;
        m.push(text(if command == STRING_UPPER_CASE {
            s.to_ascii_uppercase()
        } else {
            s.to_ascii_lowercase()
        }));
        Ok(())
    }

    /// The handler of `STRING_RIGHT | STRING_LEFT`.
    pub(crate) fn string_right(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let s = m.pop_string()?;
        let n = m.pop_int()?;
        m.push(text(if command == STRING_LEFT {
            string_left(&s, n)
        } else {
            string_right(&s, n)
        }));
        Ok(())
    }

    // InsertString 0x006502B0: handler (DAOLib dev/script_commands)
    pub(crate) fn insert_string(&mut self, m: &mut Machine) -> Result<(), String> {
        let dest = m.pop_string()?;
        let s = m.pop_string()?;
        let at = m.pop_int()?;
        m.push(text(insert_string(&dest, &s, at)));
        Ok(())
    }

    pub(crate) fn sub_string(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        let start = m.pop_int()?;
        let count = m.pop_int()?;
        m.push(text(sub_string(&s, start, count)));
        Ok(())
    }

    pub(crate) fn find_sub_string(&mut self, m: &mut Machine) -> Result<(), String> {
        let s = m.pop_string()?;
        let sub = m.pop_string()?;
        let start = m.pop_int()?;
        m.push(Value::Int(find_sub_string(&s, &sub, start)));
        Ok(())
    }

    // ResourceToString 0x00655E90: handler (DAOLib dev/script_commands)
    pub(crate) fn resource_to_string(&mut self, m: &mut Machine) -> Result<(), String> {
        let r = m.stack_pop_resource()?; // StackPopResource, 0x00655EE7
        m.push(text(r));
        Ok(())
    }

    // PrintResource 0x00653650: handler (DAOLib dev/script_commands)
    pub(crate) fn print_resource(&mut self, m: &mut Machine) -> Result<(), String> {
        let r = m.stack_pop_resource()?; // StackPopResource, 0x0065369A
        m.pop_int()?;
        self.game.print(r.to_string());
        Ok(())
    }
}
