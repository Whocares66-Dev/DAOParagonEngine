//! Movie writes to tree attributes and external drag messages.

use crate::gui::tree::Tree;
use crate::gui::{panels, portrait, system};
use crate::world::World;
use crate::world::worldmap::PinStatus;

/// Unsigned decimal array index without leading zeroes (except `"0"`).
fn parse_index(s: &str) -> Option<usize> {
    match s.as_bytes() {
        [b'0'] | [b'1'..=b'9', ..] => s.parse().ok(),
        _ => None,
    }
}

/// Boolean attribute text (`SmartData::Attribute<bool>::SetFromText`): `"1"` or `"true"` (ASCII case-insensitive).
fn parse_bool(value: &str) -> bool {
    let v = value.trim();
    v == "1" || v.eq_ignore_ascii_case("true")
}

impl Tree {
    /// `GuiFSCommand::SetValue` 0x0051BD40: the path up to the first space, the rest the value (with no space both the
    /// whole argument; [`system::gui_fs_command_set_value`]), set on the attribute (nothing for a path the tree lacks).
    /// Returns whether `path` resolved to a writable attribute.
    pub fn set_value(&mut self, args: &str) -> bool {
        let (path, value) = system::gui_fs_command_set_value(args);
        self.set_attribute(path, value)
    }

    /// Synchronous [`Self::set_value`] mutating `world` in the same call.
    pub fn set_value_in_world(&mut self, world: &mut World, args: &str) -> bool {
        let (path, value) = system::gui_fs_command_set_value(args);
        self.set_attribute_in_world(Some(world), path, value)
    }

    /// `GuiFSCommand::SetValueUnicode` 0x0051F6E0: the UTF-8 argument, to its first NUL, cut as `SetValue` cuts it and
    /// the value decoded to 16-bit units ([`system::gui_fs_command_set_value_unicode`]), set on the attribute as
    /// [`Self::set_value`] sets it (slot +0x28, 0x0051F872; nothing for a path the tree lacks).
    pub fn set_value_unicode(&mut self, args: &str) -> bool {
        let (path, value) = system::gui_fs_command_set_value_unicode(args);
        self.set_attribute(&path, &value)
    }

    /// Synchronous [`Self::set_value_unicode`] mutating `world` in the same call.
    pub fn set_value_unicode_in_world(&mut self, world: &mut World, args: &str) -> bool {
        let (path, value) = system::gui_fs_command_set_value_unicode(args);
        self.set_attribute_in_world(Some(world), &path, &value)
    }

    /// The attribute the path names set from the value (the slot +0x28 that `SetValue` 0x0051BD40 calls at 0x0051BDED
    /// and `SetValueUnicode` 0x0051F6E0 at 0x0051F872), as its type takes text: a float by the CRT's `wcstod`, an int
    /// by `SmartData::Attribute<int>::SetFromText` (0x004133C0 -> `wstringstream >> int` 0x004110F0, which leaves the
    /// previous integer intact when extraction fails), and a string as it is.
    pub fn set_attribute(&mut self, path: &str, value: &str) -> bool {
        self.set_attribute_in_world(None, path, value)
    }

    /// Like [`Self::set_attribute`], mutating `world` synchronously when present. Every writable attribute writes
    /// directly to its typed backing state; unknown paths return `false` (matching vanilla's `g_nullAttribute` no-op).
    pub fn set_attribute_in_world(&mut self, world: Option<&mut World>, path: &str, value: &str) -> bool {
        let path = &*crate::gui::tree::token_path(path);
        match path {
            // `GUI::DragonAgeGUISystem` and `GUI::GUISystem` attributes (0x00613B40, 0x00524240).
            "GUI.SelectedChar" => {
                let mut rest = value;
                if let Some(id) = crate::game::combat::read_unsigned(&mut rest) {
                    self.set_selected_char(Some(id));
                }
                true
            }
            "GUI.SelectedChar.Stats.AutoLevelUp" => {
                if let Some(world) = world {
                    self.set_auto_level(world, value);
                }
                true
            }
            "GUI.SelectedBookPage" => {
                let mut rest = value;
                if let Some(parsed) = crate::game::combat::read_int(&mut rest) {
                    self.gui_state.selected_book_page = parsed;
                }
                true
            }
            "GUI.QuickbarXMax" => {
                let mut rest = value;
                if let Some(parsed) = crate::game::combat::read_int(&mut rest) {
                    self.gui_state.quickbar_x_max = parsed;
                }
                true
            }
            "GUI.MinimapOpen" => {
                self.gui_state.minimap_open = parse_bool(value);
                true
            }
            "GUI.TooltipText" => {
                value.clone_into(&mut self.gui_state.tooltip_text);
                true
            }
            "GUI.ShowRawFormattingTags" => {
                self.gui_state.show_raw_formatting_tags = parse_bool(value);
                true
            }
            "GUI.DebugDirtyTokenObservers" => {
                self.gui_state.debug_dirty_token_observers = parse_bool(value);
                true
            }
            "GUI.DebugMoviesUnderMouse" => {
                self.gui_state.debug_movies_under_mouse = parse_bool(value);
                true
            }
            "GUI.TestString" => {
                value.clone_into(&mut self.gui_state.test_string);
                true
            }
            "GUI.TestInt" => {
                let mut rest = value;
                if let Some(parsed) = crate::game::combat::read_int(&mut rest) {
                    self.gui_state.test_int = parsed;
                }
                true
            }
            "GUI.TestInt2" => {
                let mut rest = value;
                if let Some(parsed) = crate::game::combat::read_int(&mut rest) {
                    self.gui_state.test_int2 = parsed;
                }
                true
            }
            "GUI.TestBool" => {
                self.gui_state.test_bool = parse_bool(value);
                true
            }
            "GUI.ConsoleString" => {
                value.clone_into(&mut self.gui_state.console_string);
                true
            }
            "GUI.ConsoleDefaultString" => {
                value.clone_into(&mut self.gui_state.console_default_string);
                true
            }
            "GUI.KeyboardCanceled" => {
                self.gui_state.keyboard_canceled = parse_bool(value);
                true
            }
            // Scene-specific scalar attributes.
            "GUIBookback.DisableTriggers" => {
                self.bookback.disable_triggers = parse_bool(value);
                true
            }
            "GUICharGen.TempCharName" => {
                value.clone_into(&mut self.appearance.temp_char_name);
                true
            }
            "GUICrafting.Skill" => {
                let mut rest = value;
                if let Some(skill) = crate::game::combat::read_int(&mut rest) {
                    self.crafting.skill = skill;
                }
                true
            }
            "GUIInventory.Category" => {
                let mut rest = value;
                if let Some(cat) = crate::game::combat::read_int(&mut rest) {
                    self.category = cat;
                }
                true
            }
            "GUIInventory.ShowContainer" => {
                self.container_hidden = !parse_bool(value);
                true
            }
            "GUIMain.MinimapDistance" => {
                self.mapview.minimap_distance = paragon_math::parse::wcstod_f32(value);
                true
            }
            "SaveLoad.SaveName" => {
                value.clone_into(&mut self.saves.save_name);
                true
            }
            "GameModeExplore.GUITargetedPlayer" => {
                let mut rest = value;
                if let Some(id) = crate::game::combat::read_int(&mut rest) {
                    self.mapview.targeted_player = i64::from(id);
                } else if let Ok(id) = value.trim().parse::<i64>() {
                    self.mapview.targeted_player = id;
                }
                true
            }
            // The player's attributes (CCPlayer +0x64 and +0x74, saved as 16295 and 16296), written by Map.as.
            "Player.MapZoom" => {
                let zoom = paragon_math::parse::wcstod_f32(value);
                self.map_zoom = zoom;
                if let Some(world) = world
                    && world.interface().map_zoom.to_bits() != zoom.to_bits()
                {
                    world.interface_mut().map_zoom = zoom;
                }
                true
            }
            "Player.LegendVisible" => {
                let visible = parse_bool(value);
                self.legend_visible = visible;
                if let Some(world) = world
                    && world.interface().legend_visible != visible
                {
                    world.interface_mut().legend_visible = visible;
                }
                true
            }
            // The party's attributes (`CCParty` +0x84, +0x94, +0xA4, +0xB4; saved as 16291, 16292, 16293, 16310).
            "Party.AutoLevelDefault" => {
                let auto_level = parse_bool(value);
                self.auto_level_default = auto_level;
                if let Some(world) = world
                    && world.party_state().auto_level_default != auto_level
                {
                    world.party_state_mut().auto_level_default = auto_level;
                }
                true
            }
            "Party.QuickbarLocked" => {
                let locked = parse_bool(value);
                self.quickbar_locked = locked;
                if let Some(world) = world
                    && world.party_state().quickbar_locked != locked
                {
                    world.party_state_mut().quickbar_locked = locked;
                }
                true
            }
            "Party.QuickbarExpandValue" => {
                let expand = paragon_math::parse::wcstod_f32(value);
                self.quickbar_expand = expand;
                if let Some(world) = world
                    && world.party_state().quickbar_expand.to_bits() != expand.to_bits()
                {
                    world.party_state_mut().quickbar_expand = expand;
                }
                true
            }
            "Party.HoldPositions" => {
                let hold = parse_bool(value);
                self.hold = hold;
                if let Some(world) = world
                    && world.party_state().hold != hold
                {
                    world.party_state_mut().hold = hold;
                }
                true
            }
            _ => {
                if let Some(field) = path.strip_prefix("GUI.DragData.") {
                    return self.gui_state.drag_data.set(field, value);
                }
                if let Some(field) = path.strip_prefix("GUITooltips.") {
                    return self.tooltips.set(field, value);
                }
                if let Some(field) = path.strip_prefix("GUIPopupLayer.") {
                    if self.controller.examine.set(field, value) {
                        return true;
                    }
                    return self.popup_layer.set(field, value);
                }
                if let Some(field) = path.strip_prefix("GUIItemExamine.") {
                    return self.item_examine.set(field, value);
                }
                if let Some(rest) = path.strip_prefix("GUICharGen.AppearanceSliders.") {
                    let Some(at) = rest.strip_suffix(".Value").and_then(parse_index) else {
                        return false;
                    };
                    let Some(slider) = self.appearance.sliders.get_mut(at) else {
                        return false;
                    };
                    let slider_id = slider.id;
                    if let Ok(v) = value.trim().parse::<f32>() {
                        slider.edited = Some(v);
                        // The Background slider's setter also writes the party hero (0x007FF450) synchronously.
                        if slider_id == portrait::BACKGROUND_SLIDER
                            && let Some(world) = world
                        {
                            crate::game_modes::chargen::gui_paperdoll::set_portrait_background(world, v);
                        }
                    }
                    return true;
                }
                if let Some(rest) = path
                    .strip_prefix(crate::ai::tactics::screen::TOKEN)
                    .and_then(|tail| tail.strip_prefix('.'))
                {
                    let Some(world) = world else {
                        return true;
                    };
                    let Some(creature) = self.screens_creature() else {
                        return true;
                    };
                    let fields: Vec<_> = rest.split('.').collect();
                    if crate::ai::tactics::screen::set_attribute(world, creature, &fields, value) {
                        let tactics = crate::ai::tactics::party_tactics::PartyTactics::of(world, creature).cloned();
                        for m in self.creature_views_mut().filter(|m| m.id == creature) {
                            m.tactics.clone_from(&tactics);
                        }
                        return true;
                    }
                    return false;
                }
                if let Some(option) = path.strip_prefix("ClientOptions.") {
                    return self.set_client_option(world, option, value);
                }
                if let Some(rest) = path.strip_prefix("Journal.") {
                    return self.set_journal_attribute(world, rest, value);
                }
                if let Some(rest) = path.strip_prefix("WorldMap.") {
                    return self.set_world_map_attribute(world, rest, value);
                }
                if let Some(rest) = path.strip_prefix("ArmyControl.") {
                    return self.set_army_attribute(world, rest, value);
                }
                if let Some(name) = path.strip_prefix("GUICommunityFeatures.") {
                    return self.profile.as_mut().is_some_and(|p| p.set(name, value));
                }
                if let Some(name) = path.strip_prefix("GUIJournal.") {
                    // The scene's own attributes; a name it has not is the engine's missing path, which takes nothing.
                    return self.journal_scene.set(name, value);
                }
                if let Some(rest) = path.strip_prefix("ContentManager.") {
                    return crate::gui::tree::with_parts(rest, |parts| self.content.set(parts, value));
                }
                panels::approval::set(&mut self.alerts, path, value) || self.clear_item_list(path)
            }
        }
    }

    fn set_client_option(&mut self, world: Option<&mut World>, option: &str, value: &str) -> bool {
        if matches!(option, "OnlineOptions.EnableOnlineFeatures" | "GameOptions.DemoMode") {
            return true;
        }
        if self.mod_options.contains_key(option) {
            self.mod_options.insert(option.to_owned(), value.to_owned());
            self.mod_option_changes.push((option.to_owned(), value.to_owned()));
            return true;
        }
        if !self.options.set_from_text(option, value) {
            return false;
        }
        if option == "GameOptions.ShowTutorials"
            && let Some(world) = world
        {
            world.interface_mut().tutorials.show = self.options.number("GameOptions.ShowTutorials") != 0.0;
        }
        true
    }

    fn set_journal_attribute(&mut self, world: Option<&mut World>, rest: &str, value: &str) -> bool {
        if let Some(tail) = rest.strip_prefix("PlotList.") {
            let Some(n) = tail.strip_suffix(".Updated").and_then(parse_index) else {
                return false;
            };
            let updated = parse_bool(value);
            let mut matched = false;
            if let Some(view) = self.journal.plots.get_mut(n) {
                view.updated = updated;
                matched = true;
            }
            if let Some(world) = world
                && let Some(entry) = world.plots_mut().journal.in_progress.get_mut(n)
            {
                entry.updated = updated;
                matched = true;
            }
            return matched;
        }
        if let Some(tail) = rest.strip_prefix("CompletedPlots.") {
            let Some(n) = tail.strip_suffix(".Updated").and_then(parse_index) else {
                return false;
            };
            let updated = parse_bool(value);
            let mut matched = false;
            if let Some(view) = self.journal.completed.get_mut(n) {
                view.updated = updated;
                matched = true;
            }
            if let Some(world) = world
                && let Some(entry) = world.plots_mut().journal.completed.get_mut(n)
            {
                entry.updated = updated;
                matched = true;
            }
            return matched;
        }
        if let Some(tail) = rest.strip_prefix("PlotGroups.") {
            let Some((n, member)) = tail.split_once('.') else {
                return false;
            };
            let Some(n) = parse_index(n) else {
                return false;
            };
            let open = parse_bool(value);
            let mut matched = false;
            match member {
                "ExpandedInCurrentQuests" => {
                    if let Some(view) = self.journal.groups.get_mut(n) {
                        view.expanded_in_current = open;
                        matched = true;
                    }
                    if let Some(world) = world
                        && let Some(group) = world.plots_mut().journal.groups.get_mut(n)
                    {
                        group.open_in_current = open;
                        matched = true;
                    }
                }
                "ExpandedInCompletedQuests" => {
                    if let Some(view) = self.journal.groups.get_mut(n) {
                        view.expanded_in_completed = open;
                        matched = true;
                    }
                    if let Some(world) = world
                        && let Some(group) = world.plots_mut().journal.groups.get_mut(n)
                    {
                        group.open_in_completed = open;
                        matched = true;
                    }
                }
                _ => return false,
            }
            return matched;
        }
        if let Some(tail) = rest.strip_prefix("CodexGroups.") {
            let Some((g, after_g)) = tail.split_once('.') else {
                return false;
            };
            let Some(g) = parse_index(g) else {
                return false;
            };
            let Some(e) = after_g
                .strip_prefix("CodexList.")
                .and_then(|s| s.strip_suffix(".Updated"))
                .and_then(parse_index)
            else {
                return false;
            };
            let updated = parse_bool(value);
            let mut matched = false;
            if let Some(entry) = self.journal.codex.get_mut(g).and_then(|group| group.entries.get_mut(e)) {
                entry.updated = updated;
                matched = true;
            }
            if let Some(world) = world {
                let codex = &mut world.plots_mut().journal.codex;
                if let Some(entry) = codex.groups.get_mut(g).and_then(|group| group.entries.get_mut(e)) {
                    entry.updated = updated;
                    codex.refresh_codex_updated();
                    matched = true;
                }
            }
            return matched;
        }
        false
    }

    fn set_world_map_attribute(&mut self, world: Option<&mut World>, rest: &str, value: &str) -> bool {
        if rest == "LastClickedPinIndex" {
            let mut text = value;
            if let Some(pin) = crate::game::combat::read_unsigned(&mut text) {
                self.worldmap.last_clicked_pin = pin;
                if let Some(world) = world {
                    world.world_map_mut().set_last_clicked_pin(pin);
                }
            }
            return true;
        }
        if let Some(n) = rest
            .strip_prefix("PrimaryMap.Locations.")
            .and_then(|tail| tail.strip_suffix(".RecentlyActivated"))
            .and_then(parse_index)
        {
            let active = parse_bool(value);
            let mut matched = false;
            if let Some(pin) = self.worldmap.pins.get_mut(n) {
                pin.recently_activated = active;
                matched = true;
            }
            if let Some(world) = world {
                let wm = world.world_map_mut();
                if let Some(pin_id) = wm.primary().and_then(|(_, map)| map.pins().get(n).copied()) {
                    wm.set_pin_recently_activated(pin_id, active);
                    matched = true;
                }
            }
            return matched;
        }
        if let Some(n) = rest
            .strip_prefix("FadeMap.Locations.")
            .and_then(|tail| tail.strip_suffix(".LastState"))
            .and_then(parse_index)
        {
            let mut text = value;
            let parsed = crate::game::combat::read_int(&mut text);
            let mut matched = false;
            if let Some(view) = self.fademap.as_mut()
                && let Some(slot) = view.last_states.get_mut(n)
            {
                if let Some(state) = parsed {
                    *slot = state;
                }
                matched = true;
            }
            if let Some(world) = world {
                let wm = world.world_map_mut();
                if let Some(pin_id) = wm.fade_map().and_then(|(_, map)| map.pins().get(n).copied()) {
                    if let Some(state) = parsed {
                        wm.set_pin_last_state(pin_id, PinStatus(state));
                    }
                    matched = true;
                }
            }
            return matched;
        }
        false
    }

    fn set_army_attribute(&mut self, world: Option<&mut World>, rest: &str, value: &str) -> bool {
        if rest == "NewActionSet" {
            let flag = parse_bool(value);
            if let Some(army) = self.army.as_mut() {
                army.new_action_set = flag;
            }
            if let Some(world) = world {
                world.plots_mut().actions.new_set = flag;
            }
            return true;
        }
        if let Some(n) = rest
            .strip_prefix("Armies.")
            .and_then(|tail| tail.strip_suffix(".Updated"))
            .and_then(parse_index)
        {
            let flag = parse_bool(value);
            let mut matched = false;
            if let Some(slot) = self.army.as_mut().and_then(|a| a.slots.get_mut(n)) {
                slot.updated = flag;
                matched = true;
            }
            if let Some(world) = world {
                let actions = &mut world.plots_mut().actions;
                if let Some(&maybe_row) = actions.shown.get(n) {
                    if let Some(row) = maybe_row {
                        actions.table[row].updated = flag;
                    }
                    matched = true;
                }
            }
            return matched;
        }
        false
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
