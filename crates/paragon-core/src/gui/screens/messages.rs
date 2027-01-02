//! Movie writes to tree attributes and external drag messages.

use crate::gui::tree::Tree;
use crate::gui::{panels, portrait, system};

impl Tree {
    /// `GuiFSCommand::SetValue` 0x0051BD40: the path up to the first space, the rest the value (with no space both the
    /// whole argument; [`system::gui_fs_command_set_value`]), set on
    /// the attribute (nothing for a path the tree lacks); nothing is answered. What a player's or party's attribute
    /// needs of the world is the message returned.
    pub fn set_value(&mut self, args: &str) -> Option<String> {
        let (path, value) = system::gui_fs_command_set_value(args);
        self.set_attribute(path, value)
    }

    /// `GuiFSCommand::SetValueUnicode` 0x0051F6E0: the UTF-8 argument, to its first NUL, cut as `SetValue` cuts it and
    /// the value decoded to 16-bit units
    /// ([`system::gui_fs_command_set_value_unicode`]), set on
    /// the attribute as [`Self::set_value`] sets it (slot +0x28, 0x0051F872; nothing for a path the tree lacks);
    /// nothing is answered.
    pub fn set_value_unicode(&mut self, args: &str) -> Option<String> {
        let (path, value) = system::gui_fs_command_set_value_unicode(args);
        self.set_attribute(&path, &value)
    }

    /// The attribute the path names set from the value (the slot +0x28 that `SetValue` 0x0051BD40 calls at 0x0051BDED
    /// and `SetValueUnicode` 0x0051F6E0 at 0x0051F872), as its type takes text: a float by the CRT's `wcstod`, an int
    /// by `SmartData::Attribute<int>::SetFromText` (0x004133C0 -> `wstringstream >> int` 0x004110F0, which leaves the
    /// previous integer intact when extraction fails), and a string as it is. What a player's or party's attribute
    /// needs of the world is the message returned.
    pub fn set_attribute(&mut self, path: &str, value: &str) -> Option<String> {
        let path = &*crate::gui::tree::token_path(path);
        // `DragonAgeGUISystem`'s int attributes (its constructor 0x00613B40: `SelectedBookPage` +0x138, `QuickbarXMax`
        // +0x258, which Quickbar.as writes from its layout).
        let int;
        let value = if matches!(path, "GUI.SelectedBookPage" | "GUI.QuickbarXMax") {
            let mut rest = value;
            let parsed = crate::game::combat::read_int(&mut rest)?;
            int = parsed.to_string();
            int.as_str()
        } else {
            value
        };
        match path {
            // `GUI::DragonAgeGUISystem`'s `SelectedChar` (+0x15C, `SmartData::Attribute<ObjectID, ...>`): written
            // directly by movies such as `store.gfx`'s `ComparePicker.SetGUISelectedMember`. `SetFromText` reads an
            // unsigned ObjectID (`wstringstream >> unsigned int`, leaving the current selection intact on extraction
            // failure) and never stores a text override in `written`.
            "GUI.SelectedChar" => {
                let mut rest = value;
                if let Some(id) = crate::game::combat::read_unsigned(&mut rest) {
                    self.set_selected_char(Some(id));
                }
                return None;
            }
            // The player's attributes (CCPlayer +0x64 and +0x74, saved as 16295 and 16296), written by Map.as.
            "Player.MapZoom" => self.map_zoom = paragon_math::parse::wcstod_f32(value),
            "Player.LegendVisible" => self.legend_visible = matches!(value, "true" | "1"),
            // The party's attributes (`CCParty` +0x84, +0x94, +0xA4, +0xB4; saved as 16291, 16292, 16293, 16310).
            "Party.AutoLevelDefault" => self.auto_level_default = matches!(value, "true" | "1"),
            "Party.QuickbarLocked" => self.quickbar_locked = matches!(value, "true" | "1"),
            "Party.QuickbarExpandValue" => self.quickbar_expand = paragon_math::parse::wcstod_f32(value),
            "Party.HoldPositions" => self.hold = matches!(value, "true" | "1"),
            _ => {
                // `GuiFSCommand::SetValue` 0x0051BD40 sets nothing for a path `TokenManager::Find` does not resolve: a
                // member an object the tree models fully does not have (`Scaleform.IsMac`).
                if let Some((object, member)) = path.rsplit_once('.')
                    && self.member_names(object).is_some_and(|names| !names.contains(&member))
                {
                    return None;
                }
                if let Some(name) = path.strip_prefix("GUICommunityFeatures.") {
                    self.profile.as_mut()?.set(name, value);
                    return None;
                }
                if let Some(name) = path.strip_prefix("GUIJournal.") {
                    // The scene's own attributes; a name it has not is the engine's missing path, which takes nothing.
                    self.journal_scene.set(name, value);
                    return None;
                }
                if panels::approval::set(&mut self.alerts, path, value) || self.clear_item_list(path) {
                    return None;
                }
                // The Background slider's setter also writes the party hero (0x007FF450), in the world by the message.
                let message =
                    portrait::background_set(self, path, value).map(|v| format!("{} {v}", portrait::BACKGROUND_SET));
                if let Some(written) = self.written.get_mut(path) {
                    value.clone_into(written);
                } else {
                    self.written.insert(path.to_owned(), value.to_owned());
                }
                return message;
            }
        }
        Some(format!("{path} {value}"))
    }

    /// The external drag's messages, as `DragonAgeGUISystem` registers them: `StartDraggingMessage` to its handler
    /// 0x0060F3D0 (`RegisterHandler_StartDraggingMessage` 0x0060F9A0) and `StopDraggingMessage` to 0x0060F5E0.
    /// `GUI.Dragging` is set or cleared; the movies' side (Tooltips told, the front movie recorded and told) is the
    /// host's, where the pointer is. True where the message was one of them.
    pub fn drag_message(&mut self, message: &str) -> bool {
        let mut words = message.split_whitespace();
        match words.next() {
            Some("GUI.StartDragging" | "StartDragging") => {
                // The message's two floats, 0.0 where it has none (as `CreateDefault` 0x00607EA0 makes them).
                let mut float = || words.next().and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
                let x = float();
                let y = float();
                self.drag.start((x, y));
                true
            }
            Some("GUI.StopDragging" | "StopDragging") => {
                // The message's bool, the byte its field holds (false where it has none, as `CreateDefault` 0x00607F10
                // makes it).
                let value = words.next().and_then(|w| w.parse::<u8>().ok()).is_some_and(|b| b != 0);
                self.drag.stop(value);
                true
            }
            _ => false,
        }
    }
}
