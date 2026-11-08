//! A GUI opened and closed by the host: GUI_OPENED raised once per opening, and the training events of the inventory,
//! level-up and tactics screens.

use crate::vm::events::EventData;
use crate::vm::functions::Functions;

/// script.ldf's `EVENT_TYPE_GUI_OPENED`, raised with the scene's `GUI_*` id as int 0.
pub const GUI_OPENED: i32 = 84;
const TRAINING_GUI_TACTICS_OPENED: i32 = 1061;
const TRAINING_GUI_LEVELUP_OPENED: i32 = 1062;
const TRAINING_GUI_INVENTORY_OPENED: i32 = 1063;
/// script.ldf's `GUI_INVENTORY`, `GUI_LEVEL_UP` and `GUI_TACTICS`.
const GUI_INVENTORY: i32 = 8;
const GUI_LEVEL_UP: i32 = 46;
const GUI_TACTICS: i32 = 23;

/// The training event a scene raises after EVENT_TYPE_GUI_OPENED, to the player's object
/// (`ShowScene`, 0x0060AEB0, DAOLib dev/GUI.md): the inventory's unless it is a container view, the level-up's,
/// the tactics'.
pub(super) fn training_event(scene: i32, container: bool) -> Option<i32> {
    match scene {
        GUI_INVENTORY if !container => Some(TRAINING_GUI_INVENTORY_OPENED),
        GUI_LEVEL_UP => Some(TRAINING_GUI_LEVELUP_OPENED),
        GUI_TACTICS => Some(TRAINING_GUI_TACTICS_OPENED),
        _ => None,
    }
}

/// The int 0 of EVENT_TYPE_GUI_OPENED: the scene's id, except the inventory (8) as a container's view, which sends 2
/// (`ShowScene` 0x0060AEB0, GUI.md).
pub(super) fn gui_opened_int(scene: i32, container: bool) -> i32 {
    if scene == GUI_INVENTORY && container { 2 } else { scene }
}

/// A GUI scene has been shown: the one place a screen opening is told to the scripts. The host calls this where its
/// screen goes up (the engine's `ShowScene(id)`, 0x0060AEB0, which every opening goes through: a script's
/// ShowChantersGUI/OpenStore/OpenInventory, a key's toggle, a mode's own screen). Does nothing for a scene already shown;
/// otherwise raises EVENT_TYPE_GUI_OPENED (84), `scene` its int 0 (script.ldf's `GUI_*`, 22 for the Chanter's board),
/// delivered at once (`AIMaster::DeliverNow`, 0x0064AD80) with the module as sender and receiver and the event's field +4 the
/// module (DAOLib dev/GUI.md, "ShowScene"), then the scene's training event through the tutorial control
/// ([`Functions::send_training_event`]). Scene 8 (the inventory) as a container view sends int 0 = 2, not 8 ([`gui_opened_int`]). `container` says the inventory is a container's view. Returns whether it was raised.
pub fn gui_opened(f: &mut Functions<'_>, scene: i32, container: bool) -> bool {
    if scene < 0 || !f.world.interface.gui_shown.insert(scene) {
        return false;
    }
    let module = f.world.module();
    let mut e = EventData::new(GUI_OPENED);
    e.creator = module;
    e.target = module;
    e.ints = vec![gui_opened_int(scene, container)];
    if let Err(error) = f.run_on_object(module, e) {
        f.log.push(format!("GUI_OPENED {scene}: {error}"));
    }
    // The scene's training event goes through the tutorial control (`TutorialControl::SendEvent(kind, 0)` at 0x0060AEB0's
    // tail), so only a training step waiting for it hears it, on the controlled creature.
    if let Some(kind) = training_event(scene, container) {
        f.send_training_event(kind, None);
    }
    true
}

/// A GUI scene has been closed or hidden: its shown byte is clear, so opening it again raises the event again.
pub fn gui_closed(world: &mut crate::world::World, scene: i32) {
    world.interface.gui_shown.remove(&scene);
}
