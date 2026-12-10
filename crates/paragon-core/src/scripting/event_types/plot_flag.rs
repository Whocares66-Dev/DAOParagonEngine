//! script.ldf's `EVENT_TYPE_SET_PLOT` and `EVENT_TYPE_GET_PLOT`: a plot script invoked on flag read or write
//! (`Plots::RunPlotScript` 0x0075BEA0).

use crate::game::data_arrays::{Int, Object, Text};
use crate::scripting::events::EventData;

/// `EVENT_TYPE_SET_PLOT`.
pub const SET_PLOT: i32 = 27;
/// `EVENT_TYPE_GET_PLOT`.
pub const GET_PLOT: i32 = 28;

/// The plot's GUID (`SetString(0, ..)`).
pub const GUID: Text = Text::at(0);
/// The plot's resref (`SetString(1, ..)`).
pub const RESREF: Text = Text::at(1);
/// Reserved slot 0 (always 0) (`SetInteger(0, 0)`).
pub const RESERVED: Int = Int::at(0);
/// The plot flag index (`SetInteger(1, ..)`).
pub const FLAG: Int = Int::at(1);
/// The new boolean flag value (`SetInteger(2, ..)`).
pub const VALUE: Int = Int::at(2);
/// The previous boolean flag value (`SetInteger(3, ..)`).
pub const OLD: Int = Int::at(3);
/// Whether the flag is a defined flag (`SetInteger(4, ..)`).
pub const DEFINED: Int = Int::at(4);
/// The plot's entry type (`SetInteger(5, ..)`).
pub const ENTRY_TYPE: Int = Int::at(5);
/// The owner object (`SetObject(0, ..)`).
pub const OWNER: Object = Object::at(0);

/// Arguments for [`plot_script`].
pub struct PlotScriptArgs<'a> {
    pub kind: i32,
    pub caller: u32,
    pub guid: &'a str,
    pub resref: &'a str,
    pub flag: i32,
    pub value: bool,
    pub old: bool,
    pub defined: bool,
    pub entry_type: i32,
    pub owner: u32,
}

/// `Plots::RunPlotScript` (0x0075BEA0): `kind` (`SET_PLOT` or `GET_PLOT`), creator the controlled creature, target
/// left invalid, strings `[guid, resref]`, ints `[0, flag, value, old, defined, entry_type]`, object 0 `owner`.
pub fn plot_script(args: PlotScriptArgs<'_>) -> EventData {
    let mut e = EventData::new(args.kind);
    e.creator = args.caller;
    e.data.set(GUID, args.guid.to_owned());
    e.data.set(RESREF, args.resref.to_owned());
    e.data.set(RESERVED, 0);
    e.data.set(FLAG, args.flag);
    e.data.set(VALUE, i32::from(args.value));
    e.data.set(OLD, i32::from(args.old));
    e.data.set(DEFINED, i32::from(args.defined));
    e.data.set(ENTRY_TYPE, args.entry_type);
    e.data.set(OWNER, args.owner);
    e
}
