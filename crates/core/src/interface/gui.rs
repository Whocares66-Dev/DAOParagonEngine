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

/// The character `SetValue`'s argument is cut at (`PUSH 0x20` at 0x0051BD7F, `std::wstring::find` from 0).
const SET_VALUE_SEPARATOR: char = '\u{20}';

/// `GuiFSCommand::SetValue` 0x0051BD40, a movie's "<attribute path> <value>": the path whose attribute is set and the
/// text it is set from. The argument is not trimmed: it is cut at its first space (0x0051BD8D); the path is the text
/// before it (`substr(0, pos)`, 0x0051BDA0) and the value all after it (`substr(pos + 1)`, 0x0051BDB9). With no space the
/// find answers npos: the path is the whole argument, and npos + 1 wraps to 0, so the value is the whole argument too.
/// The attribute (`TokenManager::Get` then `Find`) is set through its own slot +0x28 only where it is neither null nor
/// the null attribute (0x0051BDD6 to 0x0051BDED): a path the tree lacks takes nothing.
pub fn gui_fs_command_set_value(args: &str) -> (&str, &str) {
    args.split_once(SET_VALUE_SEPARATOR).unwrap_or((args, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GuiFSCommand::SetValue` 0x0051BD40 cuts at the first space (find of 0x20 from 0, 0x0051BD8D): the path before it,
    /// the value all of what follows (`substr(pos + 1)`, 0x0051BDB9), later spaces and all.
    #[test]
    fn set_value_0x0051bd40_cuts_at_the_first_space() {
        assert_eq!(gui_fs_command_set_value("GUI.X 1"), ("GUI.X", "1"));
        assert_eq!(
            gui_fs_command_set_value("GUI.Name Two Words "),
            ("GUI.Name", "Two Words ")
        );
        assert_eq!(gui_fs_command_set_value("GUI.X  1"), ("GUI.X", " 1"));
        let cut = format!("GUI.Y{SET_VALUE_SEPARATOR}2");
        assert_eq!(gui_fs_command_set_value(&cut), ("GUI.Y", "2"));
        // A tab is not the cut: with no space the whole argument is both.
        assert_eq!(gui_fs_command_set_value("GUI.X\t1"), ("GUI.X\t1", "GUI.X\t1"));
    }

    /// The argument is not trimmed: a leading space is the first space (position 0), so the path is empty and the value
    /// the rest.
    #[test]
    fn set_value_0x0051bd40_does_not_trim_a_leading_space() {
        assert_eq!(gui_fs_command_set_value(" GUI.X 1"), ("", "GUI.X 1"));
        assert_eq!(gui_fs_command_set_value(" "), ("", ""));
    }

    /// With no space the find answers npos: the path is the whole argument (`substr(0, npos)`), and npos + 1 wraps to 0
    /// (0x0051BDA7), so the value is the whole argument too.
    #[test]
    fn set_value_0x0051bd40_with_no_space_takes_the_whole_argument_as_path_and_value() {
        assert_eq!(gui_fs_command_set_value("GUI.X"), ("GUI.X", "GUI.X"));
        assert_eq!(gui_fs_command_set_value(""), ("", ""));
    }

    /// A space that ends the argument gives the path before it and an empty value.
    #[test]
    fn set_value_0x0051bd40_with_a_trailing_space_gives_an_empty_value() {
        assert_eq!(gui_fs_command_set_value("GUI.X "), ("GUI.X", ""));
    }
}
