//! engineevents (m2da_base 114, Engine Events): one row an engine event type, naming the script that handles it
//! regardless of the receiver's own script (`CCObject::RunEventScript` 0x00698960).

use super::table;

table! { engineevents = 114 {
    /// The script run for the event type in place of the event's or object's own; empty where absent, none
    /// (`CCObject::RunEventScript` 0x00698960).
    script: Text "Script" 0xF333FE09, absent "";
} }
