//! script.ldf's `EVENT_TYPE_GUI_OPENED`: a GUI scene has been shown (`ShowScene` 0x0060AEB0).

use crate::game::data_arrays::Int;
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 84;

/// The shown scene's id (or 2 for inventory opened as a container view) (`SetInteger(0, ..)`).
pub const SCENE: Int = Int::at(0);

/// Part of `GUI::DragonAgeGUISystem::ShowScene` (0x0060AEB0): creator the module, int 0 the scene id.
pub(crate) fn show_scene(module: u32, scene: i32) -> EventData {
    let mut e = EventData::from_creator(KIND, module);
    e.data.set(SCENE, scene);
    e
}
