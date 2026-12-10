//! script.ldf's `EVENT_TYPE_PLOT_COMPLETED`: a quest was completed in the journal (`Journal::CompletePlot`).

use crate::game::data_arrays::Text;
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 98;

/// The completed plot's display name (`SetString(0, ..)`).
pub const NAME: Text = Text::at(0);

/// `Journal::CompletePlot` (0x006F5380) and `Journal::CompletePlotGroup` (0x006F5DA0): creator and target the module,
/// string 0 the plot name.
pub fn completed(module: u32, name: String) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = module;
    e.target = module;
    e.data.set(NAME, name);
    e
}
