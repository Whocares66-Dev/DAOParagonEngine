//! loadhints (m2da_base 206): the default screen hints.

use super::table;

table! { loadhints = 206 {
    /// The hint's talk-table reference (0x00660EE0). A missing cell leaves the current hint in place.
    str_ref: Int "StrRef" 0x406341BE via hash, absent by reader;
} }
