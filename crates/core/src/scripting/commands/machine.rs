//! The machine's own script commands (printing, conversions, local variables, events, maths, strings): the string commands' table and the handlers' files.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ABS, ANGLE_TO_VECTOR, CHAR_TO_INT, EC_SPLIT_STRING, FEET_TO_METERS, FIND_SUB_STRING,
    GET_DISTANCE_BETWEEN_LOCATIONS, GET_VECTOR_MAGNITUDE, GET_VECTOR_NORMALIZE, HEX_STRING_TO_INT, INSERT_STRING,
    INT_TO_CHAR, INT_TO_HEX_STRING, IS_VECTOR_EMPTY, LOG, OBJECT_TO_STRING, POW, PRINT_RESOURCE, RESOURCE_TO_STRING,
    SQRT, STRING_LEFT, STRING_LOWER_CASE, STRING_RIGHT, STRING_TO_FLOAT, STRING_TO_VECTOR, STRING_UPPER_CASE,
    SUB_STRING, VECTOR_TO_ANGLE, VECTOR_TO_STRING, YARDS_TO_METERS,
};
use crate::scripting::machine::Machine;

mod conversions;
mod events;
mod local_variables;
mod maths;
mod object_identity;
mod printing;
mod scripts;
mod strings;
#[cfg(test)]
pub(crate) mod tests_support;

impl Functions<'_> {
    pub(crate) fn string_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            ABS => self.abs(m),
            27..=LOG | SQRT | FEET_TO_METERS | YARDS_TO_METERS => self.fabs(m, command),
            POW => self.pow(m),
            GET_DISTANCE_BETWEEN_LOCATIONS => self.get_distance_between_locations(m),
            IS_VECTOR_EMPTY => self.is_vector_empty(m),
            GET_VECTOR_MAGNITUDE => self.get_vector_magnitude(m),
            GET_VECTOR_NORMALIZE => self.get_vector_normalize(m),
            ANGLE_TO_VECTOR => self.angle_to_vector(m),
            VECTOR_TO_ANGLE => self.vector_to_angle(m),
            STRING_TO_FLOAT => self.string_to_float(m),
            OBJECT_TO_STRING => self.object_to_string(m),
            VECTOR_TO_STRING => self.vector_to_string(m),
            STRING_TO_VECTOR => self.string_to_vector(m),
            EC_SPLIT_STRING => self.ec_split_string(m),
            INT_TO_HEX_STRING => self.int_to_hex_string(m),
            HEX_STRING_TO_INT => self.hex_string_to_int(m),
            CHAR_TO_INT => self.char_to_int(m),
            INT_TO_CHAR => self.int_to_char(m),
            STRING_UPPER_CASE | STRING_LOWER_CASE => self.string_upper_case(m, command),
            STRING_RIGHT | STRING_LEFT => self.string_right(m, command),
            INSERT_STRING => self.insert_string(m),
            SUB_STRING => self.sub_string(m),
            FIND_SUB_STRING => self.find_sub_string(m),
            RESOURCE_TO_STRING => self.resource_to_string(m),
            PRINT_RESOURCE => self.print_resource(m),
            _ => unreachable!("handles() lists only these"),
        }
    }
}
