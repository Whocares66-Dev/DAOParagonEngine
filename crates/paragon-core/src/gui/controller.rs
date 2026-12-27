//! Pure, headless controller state and console Scaleform UI protocol rules.
//!
//! Covers:
//! - Active input device mode ([`InputDeviceMode`]) and button glyph family ([`ControllerGlyphs`]);
//! - Scaleform `_global.Gamepad` button IDs, event types, and stick/D-pad directional repeat;
//! - Mapping between logical scene movie names and their console versions (`gp_*.gfx`);
//! - Console HUD visibility (`battlemenu`, `radialquickbar`) and the radial wheel's slots.

/// Active input modality driving the interface and prompts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InputDeviceMode {
    #[default]
    KeyboardMouse,
    Gamepad,
}

/// Button glyph family advertised to console `.gfx` movies through `Scaleform.Platform`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ControllerGlyphs {
    /// Xbox 360 / standard XInput glyphs (`Scaleform.Platform == "XBOX"`).
    #[default]
    Xbox,
    /// PlayStation DualShock / DualSense glyphs (`Scaleform.Platform == "PS3"`).
    PlayStation,
}

impl ControllerGlyphs {
    /// Value returned for `Scaleform.Platform` when gamepad UI mode is active.
    pub const fn platform_str(self) -> &'static str {
        match self {
            Self::Xbox => "XBOX",
            Self::PlayStation => "PS3",
        }
    }

    /// The name of the button a talk-table mark stands for (`<RT/>` is `RT`, or `R2` on a PlayStation controller): the
    /// console's own marks, and the PC's keys for what a button of Paragon's does or leads to (`input/controller.rs`;
    /// docs/CONTROLLER.md). `None` for any other mark, a key with no such button among them.
    fn marked_button(self, mark: &str) -> Option<&'static str> {
        let (xbox, playstation) = match mark {
            "A" | "GUIInteractionEnter" => ("A", "Cross"),
            "B" => ("B", "Circle"),
            "X" => ("X", "Square"),
            "Y" => ("Y", "Triangle"),
            "LB" => ("LB", "L1"),
            "RB" => ("RB", "R1"),
            "LT" => ("LT", "L2"),
            "RT" => ("RT", "R2"),
            "Back" => ("Back", "Select"),
            "theleftstick" => ("the left stick", "the left stick"),
            "therightstick" => ("the right stick", "the right stick"),
            "theleftstickbutton" => ("the left stick", "L3"),
            "therightstickbutton" => ("the right stick", "R3"),
            "theDpad" => ("the D-pad", "the directional buttons"),
            "left" => ("left", "left"),
            "right" => ("right", "right"),
            "PauseKey" => ("D-pad Up", "D-pad Up"),
            "ZoomInMouse" | "ZoomOutMouse" => ("D-pad Down", "D-pad Down"),
            "HighlightKey" => ("the left stick", "L3"),
            "MainMenuKey" => ("Start", "Start"),
            // The book, whose pages LT and RT turn.
            "InventoryKey" | "JournalKey" | "AreaMapKey" | "CharacterRecordKey" | "SkillsKey" | "SpellsTalentsKey" => {
                return self.marked_button("Back");
            }
            // The radial menu, which has the tactics and the party's orders.
            "TacticsKey" | "HoldPositionsKey" => return self.marked_button("LT"),
            _ => return None,
        };
        Some(match self {
            Self::Xbox => xbox,
            Self::PlayStation => playstation,
        })
    }

    /// `text` with the buttons its marks stand for (`Press <RT/> to access three additional battle menu slots.`). The
    /// console's movies pass every text with a tag through `ReplaceDesignerTags` (`TextField.ProcessText`), but the PC's
    /// exe has no case for the console's marks (`ExpandDesignerTag` 0x0051D620), and a text field drops a tag it does
    /// not know. Whether the console's exe put a picture or a name there is not read (inferred: a name serves).
    pub fn name_buttons(self, text: String) -> String {
        if !text.contains("/>") {
            return text;
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(open) = rest.find('<') {
            out.push_str(&rest[..open]);
            rest = &rest[open..];
            let named = rest[1..]
                .split_once("/>")
                .and_then(|(mark, tail)| Some((self.marked_button(mark)?, tail)));
            if let Some((name, tail)) = named {
                out.push_str(name);
                rest = tail;
            } else {
                out.push('<');
                rest = &rest[1..];
            }
        }
        out + rest
    }
}

/// Startup/user preference for controller UI integration (`PARAGON_CONTROLLER`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ControllerPreference {
    /// Automatically switch between PC and console UI as gamepad or keyboard/mouse input arrives.
    #[default]
    Auto,
    /// Start in gamepad mode with the selected glyph set (still allows switching if desired).
    ForceGamepad(ControllerGlyphs),
    /// Keep classic PC UI movies even when a gamepad is connected.
    Disabled,
}

impl ControllerPreference {
    /// Parses `PARAGON_CONTROLLER` (`auto`, `on`/`xbox`, `ps`/`ps3`/`playstation`, `off`/`false`/`0`).
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "off" | "disabled" | "pc" => Self::Disabled,
            "1" | "true" | "on" | "xbox" | "xbox360" | "gamepad" => Self::ForceGamepad(ControllerGlyphs::Xbox),
            "ps" | "ps3" | "ps4" | "ps5" | "playstation" | "dualsense" | "dualshock" => {
                Self::ForceGamepad(ControllerGlyphs::PlayStation)
            }
            _ => Self::Auto,
        }
    }
}

/// 1-indexed button IDs defined by `_global.Gamepad` inside the console `.gfx` movies.
pub mod button_id {
    pub const DPAD_UP: u8 = 1;
    pub const DPAD_DOWN: u8 = 2;
    pub const DPAD_LEFT: u8 = 3;
    pub const DPAD_RIGHT: u8 = 4;
    pub const START: u8 = 5;
    pub const BACK: u8 = 6;
    pub const LEFT_THUMB: u8 = 7;
    pub const RIGHT_THUMB: u8 = 8;
    pub const LEFT_SHOULDER: u8 = 9;
    pub const RIGHT_SHOULDER: u8 = 10;
    pub const BOTTOM_ACTION: u8 = 11;
    pub const RIGHT_ACTION: u8 = 12;
    pub const LEFT_ACTION: u8 = 13;
    pub const TOP_ACTION: u8 = 14;
    pub const LEFT_THUMB_UP: u8 = 15;
    pub const LEFT_THUMB_DOWN: u8 = 16;
    pub const LEFT_THUMB_LEFT: u8 = 17;
    pub const LEFT_THUMB_RIGHT: u8 = 18;
    pub const RIGHT_THUMB_UP: u8 = 23;
    pub const RIGHT_THUMB_DOWN: u8 = 24;
    pub const RIGHT_THUMB_LEFT: u8 = 25;
    pub const RIGHT_THUMB_RIGHT: u8 = 26;
    pub const LEFT_TRIGGER: u8 = 31;
    pub const RIGHT_TRIGGER: u8 = 32;
}

/// Event type constants expected by `Gamepad.ReportGamepadEvent(buttonId, eventType)`.
pub mod event_type {
    pub const PRESSED: u32 = 65_536;
    pub const RELEASED: u32 = 131_072;
    pub const REPEAT: u32 = 196_608;
}

/// A single button event delivered to a console `.gfx` movie via `Gamepad.ReportGamepadEvent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamepadMovieEvent {
    pub button: u8,
    pub event_type: u32,
}

impl GamepadMovieEvent {
    pub const fn pressed(button: u8) -> Self {
        Self {
            button,
            event_type: event_type::PRESSED,
        }
    }

    pub const fn released(button: u8) -> Self {
        Self {
            button,
            event_type: event_type::RELEASED,
        }
    }

    pub const fn repeat(button: u8) -> Self {
        Self {
            button,
            event_type: event_type::REPEAT,
        }
    }
}

/// Live analog stick and trigger values exposed through `Scaleform.Gamepad_*`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControllerAnalog {
    pub thumb_lx: f32,
    pub thumb_ly: f32,
    pub thumb_rx: f32,
    pub thumb_ry: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

/// Item examine popup tokens read by `gp_popuplayer.gfx` (`GUIPopupLayer.Examine*`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExaminePopupState {
    pub open: bool,
    pub header: String,
    pub icon: String,
    pub text: String,
    pub value: String,
    pub item_id: String,
    pub token: String,
    pub compare: String,
    pub action_label: String,
    pub action_state: i32,
}

impl Default for ExaminePopupState {
    fn default() -> Self {
        Self {
            open: false,
            header: String::new(),
            icon: String::new(),
            text: String::new(),
            value: "0".into(),
            // `DAUtils.IsItemExamineWindowOpen` checks `GetNumber("GUIPopupLayer.ExamineItem") != 4294967295`.
            item_id: crate::scripting::value::OBJECT_INVALID.to_string(),
            token: String::new(),
            compare: "0".into(),
            action_label: String::new(),
            action_state: 0,
        }
    }
}

/// Number of quickbar slots on the console Battle Menu (2 pages × 3 buttons: X, Y, B).
pub const BATTLE_MENU_SLOTS: usize = 6;
/// Number of quickbar slots per Battle Menu page.
pub const BATTLE_MENU_PAGE_SIZE: usize = 3;

/// Active top-level HUD/menu presentation mode: PC mouse-and-keyboard or console gamepad.
///
/// Serves as the single source of truth separating PC-only UI (`quickbar`, `navbar`, `armycontrol`,
/// `tooltips`, PC `FloatyStats`) from console-only UI (`battlemenu`, `radialquickbar`, console `FloatyCapsule`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiMode {
    #[default]
    Pc,
    Console,
}

/// Controller UI state embedded on [`Tree`] so token reads, observers, and scene visibility share one source of truth.
#[derive(Clone, Debug, PartialEq)]
pub struct ControllerTreeState {
    /// Whether gamepad UI mode is currently active. Defaults to `false` (PC mode).
    pub active: bool,
    /// Whether the console's movies (`battlemenu.gfx`, `radialquickbar.gfx`, `gp_*.gfx`) are installed
    /// (`tools/install_controller_ui.py`).
    pub console_movies_available: bool,
    /// What the names of the console files of the campaign being played start with (`ep1_`), empty in the main game.
    pub campaign_prefix: std::sync::Arc<str>,
    /// Active glyph family (`XBOX` vs `PS3`) when [`Self::active`] is true.
    pub glyphs: ControllerGlyphs,
    /// Whether the radial quickbar wheel is logically open (LT held or toggled).
    pub radial_open: bool,
    /// `ClientOptions.GameOptions.RadialToggle`: `false` = hold LT, `true` = press LT to toggle.
    pub radial_toggle: bool,
    /// `ClientOptions.GameOptions.PotionOption`: `0` = weakest poultice, `1` = best fit for wound.
    pub potion_option: i32,
    /// `GUI.RadialPage`: active console Battle Menu quickslot page (`0` or `1`).
    pub radial_page: i32,
    /// Live analog axes/triggers for `Scaleform.Gamepad_*`.
    pub analog: ControllerAnalog,
    /// `GUI.AbilityScene`: active console ability scene tab (`0` = spells/talents, `1` = skills).
    pub ability_scene: i32,
    /// `Party.HealingPotionCount`: total healing poultices available in the party backpack.
    pub healing_potion_count: i32,
    /// `GUI.HasAbilities`, `GUI.HasPotions`, `GUI.HasModalAbilities`, `GUI.HasPoisons`, `GUI.HasLitany`.
    pub has_abilities: bool,
    pub has_potions: bool,
    pub has_modal_abilities: bool,
    pub has_poisons: bool,
    pub has_litany: bool,
    /// `GUIPopupLayer.Examine*` state.
    pub examine: ExaminePopupState,
    /// The items the player put with the junk (`GUI.SelectedChar.JunkItem`).
    pub junk_items: std::collections::BTreeSet<u32>,
    /// Active radial sub-wheel page category (`DAConstants.RADIAL_MENU_PAGE_*`, `-1` for inner ring).
    pub radial_category: i32,
    /// Current 10-slot pagination offset inside [`Self::radial_slots`].
    pub radial_subpage: usize,
    /// The active radial sub-wheel's abilities and items ([`Self::radial_slot`]).
    pub radial_slots: Vec<crate::gui::views::Slot>,
    /// The keyboard a movie asked for (`GUI.ConsoleEnterStringMessage`), while it is up.
    pub text_entry: Option<crate::gui::text_entry::TextEntry>,
}

/// Number of outer sub-wheel slots shown per page in `radialquickbar.gfx` (`Quickslot_1..10` = indices `12..21`).
pub const RADIAL_SUBWHEEL_START: usize = 12;
pub const RADIAL_SUBWHEEL_PAGE_SIZE: usize = 10;

/// `DAConstants.RADIAL_MENU_PAGE_*` values sent with `GUI.RMUpdateAbilitiesMessage`.
pub mod radial_page {
    pub const INNER: i32 = -1;
    pub const ABILITIES: i32 = 0;
    pub const POTIONS: i32 = 1;
    pub const MODAL_ABILITIES: i32 = 2;
    pub const TRAPS: i32 = 3;
    pub const POISONS: i32 = 5;
    pub const PLOT: i32 = 7;
    pub const ADVANCED: i32 = 8;
}

impl Default for ControllerTreeState {
    fn default() -> Self {
        Self {
            active: false,
            console_movies_available: false,
            campaign_prefix: "".into(),
            glyphs: ControllerGlyphs::Xbox,
            radial_open: false,
            radial_toggle: false,
            potion_option: 1,
            radial_page: 0,
            analog: ControllerAnalog::default(),
            ability_scene: 0,
            healing_potion_count: 0,
            has_abilities: false,
            has_potions: false,
            has_modal_abilities: false,
            has_poisons: false,
            has_litany: false,
            examine: ExaminePopupState::default(),
            junk_items: std::collections::BTreeSet::new(),
            radial_category: radial_page::INNER,
            radial_subpage: 0,
            radial_slots: Vec::new(),
            text_entry: None,
        }
    }
}

impl ControllerTreeState {
    /// Value returned for `Scaleform.Platform`: `"PC"` unless gamepad UI mode is active with console movies.
    pub const fn platform_name(&self) -> &'static str {
        if self.active && self.console_movies_available {
            self.glyphs.platform_str()
        } else {
            "PC"
        }
    }

    /// Active interface presentation mode ([`UiMode::Pc`] or [`UiMode::Console`]).
    pub const fn ui_mode(&self) -> UiMode {
        if self.console_ui_active() {
            UiMode::Console
        } else {
            UiMode::Pc
        }
    }

    /// True when console `.gfx` movies should replace PC movies and the console HUD (`battlemenu`, `radialquickbar`)
    /// should replace PC `quickbar` / `navbar`.
    pub const fn console_ui_active(&self) -> bool {
        self.active && self.console_movies_available
    }

    /// Maps a Battle Menu button index (`0..3`: X, Y, B) on the current [`Self::radial_page`] to its quickbar slot (`0..6`).
    pub fn quickslot_for_button(&self, button_index: usize) -> usize {
        let page = usize::from(self.radial_page != 0);
        page * BATTLE_MENU_PAGE_SIZE + button_index.min(BATTLE_MENU_PAGE_SIZE - 1)
    }

    /// Marks an item object ID as Junk (`GUI.SelectedChar.JunkItem`).
    pub fn junk_item(&mut self, id: u32) {
        self.junk_items.insert(id);
    }

    /// Removes an item object ID from Junk (`GUI.SelectedChar.UnJunkItem`).
    pub fn unjunk_item(&mut self, id: u32) {
        self.junk_items.remove(&id);
    }

    /// Retains only junk item IDs still present in the party backpack.
    pub fn prune_junk(&mut self, is_live: impl Fn(u32) -> bool) {
        self.junk_items.retain(|&id| is_live(id));
    }

    /// The radial sub-wheel's slot that the console's movies read as the creature's quickbar slot `index`
    /// (`QuickSlots.12` to `.21`, radialquickbar.gfx's `Quickslot_1` to `_10`), or none for a slot of the bar itself.
    pub fn radial_slot(&self, index: usize) -> Option<Option<&crate::gui::views::Slot>> {
        let place = index
            .checked_sub(RADIAL_SUBWHEEL_START)
            .filter(|&n| n < RADIAL_SUBWHEEL_PAGE_SIZE && self.console_ui_active())?;
        Some(
            self.radial_slots
                .get(self.radial_subpage * RADIAL_SUBWHEEL_PAGE_SIZE + place),
        )
    }

    /// Whether `GUI.NextRadialPage` should be enabled (more sub-wheel pages while radial wheel is open,
    /// or Battle Menu page 0 -> 1 otherwise).
    pub fn has_next_radial_page(&self) -> bool {
        if self.radial_open && self.radial_category >= 0 {
            (self.radial_subpage + 1) * RADIAL_SUBWHEEL_PAGE_SIZE < self.radial_slots.len()
        } else {
            self.radial_page == 0
        }
    }

    /// Whether `GUI.PrevRadialPage` should be enabled.
    pub fn has_prev_radial_page(&self) -> bool {
        if self.radial_open && self.radial_category >= 0 {
            self.radial_subpage > 0
        } else {
            self.radial_page > 0
        }
    }

    /// Advances to the next radial sub-wheel page (when a sub-wheel is active) or toggles Battle Menu page `0`/`1`.
    pub fn next_page(&mut self) {
        if self.radial_open && self.radial_category >= 0 {
            if (self.radial_subpage + 1) * RADIAL_SUBWHEEL_PAGE_SIZE < self.radial_slots.len() {
                self.radial_subpage += 1;
            }
        } else {
            self.radial_page = i32::from(self.radial_page == 0);
        }
    }

    /// Steps to the previous radial sub-wheel page (when a sub-wheel is active) or toggles Battle Menu page `0`/`1`.
    pub fn prev_page(&mut self) {
        if self.radial_open && self.radial_category >= 0 {
            self.radial_subpage = self.radial_subpage.saturating_sub(1);
        } else {
            self.radial_page = i32::from(self.radial_page == 0);
        }
    }
}

/// `bitm_base.gda` base item IDs for DAO consumable categories.
pub mod consumable_base_item {
    /// `Other - Herbalism Item` (health poultices, lyrium potions, salves, balms, injury kits).
    pub const HERBALISM: i32 = 113;
    /// `Other - Poison Making Item` (poisons, weapon coatings, bombs, grenades, flasks).
    pub const POISON: i32 = 114;
    /// `Other - Trap Making Item` (traps and lures).
    pub const TRAP: i32 = 115;
}

/// `abi_base.gda` `UseType` and `GUIType` constants used by the console radial sub-wheels.
pub mod ability_category {
    /// `abi_base.UseType` for sustained/modal abilities (matches `PartyTactics::ListModalAbilities`).
    pub const USE_TYPE_MODAL: i32 = 2;
    /// `abi_base.UseType` for activated spells, talents, and item abilities (matches `PartyTactics::ListAbilities`).
    pub const USE_TYPE_ACTIVATED: i32 = 4;
    /// `guitypes.gda` row 6 (`Plot`: Litany of Adralla, Kolgrim's Horn, unique plot item powers).
    pub const GUI_TYPE_PLOT: i32 = 6;
    /// `guitypes.gda` rows hidden from the player's spell/talent wheels.
    pub const GUI_TYPE_HIDDEN: i32 = 12;
    pub const GUI_TYPE_ITEM_ACTIVE_HIDDEN: i32 = 14;
    pub const GUI_TYPE_ITEM_PASSIVE_HIDDEN: i32 = 15;
}

/// Returns the potency tier (`1` = Lesser .. `5` = Master) if an item's `abi_base` ability is a DAO health poultice.
///
/// Uses the canonical `abi_base.gda` IDs (`200010..=200013` in Origins) and falls back to the untranslated internal
/// `abi_base.Label` column (`*HEALTH_POULTICE*`) for Awakening/DLC/mod poultices on Herbalism items (`bitm_base == 113`).
pub fn health_poultice_tier(ability: i32, base_item: i32, abi_label: &str) -> Option<u8> {
    match ability {
        200_010 => Some(1), // ITEM_LESSER_HEALTH_POULTICE
        200_011 => Some(2), // ITEM_HEALTH_POULTICE
        200_012 => Some(3), // ITEM_GREATER_HEALTH_POULTICE
        200_013 => Some(4), // ITEM_POTENT_HEALTH_POULTICE
        _ => {
            if base_item != consumable_base_item::HERBALISM {
                return None;
            }
            let lbl = abi_label.to_ascii_uppercase();
            if !lbl.contains("HEALTH_POULTICE") {
                return None;
            }
            if lbl.contains("LESSER") {
                Some(1)
            } else if lbl.contains("MASTER") || lbl.contains("SUPREME") {
                Some(5)
            } else if lbl.contains("POTENT") {
                Some(4)
            } else if lbl.contains("GREATER") {
                Some(3)
            } else {
                Some(2)
            }
        }
    }
}

/// Classifies an item's `bitm_base` row and `abi_base` `GUIType` into a [`radial_page`] consumable category.
pub fn consumable_radial_category(base_item: i32, abi_gui_type: Option<i32>) -> Option<i32> {
    if abi_gui_type == Some(ability_category::GUI_TYPE_PLOT) {
        return Some(radial_page::PLOT);
    }
    match base_item {
        consumable_base_item::HERBALISM => Some(radial_page::POTIONS),
        consumable_base_item::POISON => Some(radial_page::POISONS),
        consumable_base_item::TRAP => Some(radial_page::TRAPS),
        _ => None,
    }
}

/// Chooses the health poultice to drink for `GameModeExplore.UseBestHealthPotionMessage`.
///
/// Each candidate is `(item_id, ability_id, tier, cost)`.
/// - `use_most_appropriate == false` (`PotionOption == 0`): picks the weakest poultice available.
/// - `use_most_appropriate == true` (`PotionOption == 1`): picks the weakest poultice strong enough for the missing
///   health fraction, falling back to the strongest available poultice.
pub fn select_best_health_poultice(
    candidates: &[(u32, i32, u8, i32)],
    missing_hp: f32,
    max_hp: f32,
    use_most_appropriate: bool,
) -> Option<(u32, i32)> {
    if candidates.is_empty() {
        return None;
    }
    let mut sorted = candidates.to_vec();
    sorted.sort_by_key(|&(_, _, tier, cost)| (tier, cost));
    if !use_most_appropriate {
        return sorted.first().map(|&(id, ability, _, _)| (id, ability));
    }
    let frac = (missing_hp / max_hp.max(1.0)).clamp(0.0, 1.0);
    let desired_tier: u8 = if frac <= 0.25 {
        1
    } else if frac <= 0.45 {
        2
    } else if frac <= 0.65 {
        3
    } else if frac <= 0.85 {
        4
    } else {
        5
    };
    sorted
        .iter()
        .find(|&&(_, _, tier, _)| tier >= desired_tier)
        .or_else(|| sorted.last())
        .map(|&(id, ability, _, _)| (id, ability))
}

/// Stateful directional repeat generator converting held stick/D-pad directions into Scaleform `Gamepad` events.
#[derive(Clone, Debug, Default)]
pub struct DirectionRepeater {
    held: [bool; 4],
    timers: [f32; 4],
    repeating: [bool; 4],
}

/// Delay before a held menu direction starts repeating (seconds).
pub const REPEAT_INITIAL_DELAY: f32 = 0.36;
/// Interval between subsequent menu repeat ticks (seconds).
pub const REPEAT_INTERVAL: f32 = 0.11;
/// Analog axis deflection required to trigger a directional menu step.
pub const STICK_DIRECTION_THRESHOLD: f32 = 0.55;
/// Hysteresis release threshold to avoid chatter near the edge.
pub const STICK_RELEASE_THRESHOLD: f32 = 0.35;

impl DirectionRepeater {
    /// Updates one 4-way directional group (`[up, down, left, right]`) and appends Press/Repeat/Release events.
    pub fn update(&mut self, desired: [bool; 4], buttons: [u8; 4], dt: f32, out: &mut Vec<GamepadMovieEvent>) {
        for i in 0..4 {
            match (self.held[i], desired[i]) {
                (false, true) => {
                    self.held[i] = true;
                    self.timers[i] = 0.0;
                    self.repeating[i] = false;
                    out.push(GamepadMovieEvent::pressed(buttons[i]));
                }
                (true, false) => {
                    self.held[i] = false;
                    self.timers[i] = 0.0;
                    self.repeating[i] = false;
                    out.push(GamepadMovieEvent::released(buttons[i]));
                }
                (true, true) => {
                    self.timers[i] += dt;
                    let threshold = if self.repeating[i] {
                        REPEAT_INTERVAL
                    } else {
                        REPEAT_INITIAL_DELAY
                    };
                    if self.timers[i] >= threshold {
                        self.timers[i] -= threshold;
                        self.repeating[i] = true;
                        out.push(GamepadMovieEvent::repeat(buttons[i]));
                    }
                }
                (false, false) => {}
            }
        }
    }

    /// Updates from an analog stick `(x, y)` (where `+y` is up, `+x` is right) using hysteresis.
    pub fn update_stick(&mut self, x: f32, y: f32, buttons: [u8; 4], dt: f32, out: &mut Vec<GamepadMovieEvent>) {
        let active = |axis: f32, was: bool| {
            let threshold = if was {
                STICK_RELEASE_THRESHOLD
            } else {
                STICK_DIRECTION_THRESHOLD
            };
            axis >= threshold
        };
        let desired = [
            active(y, self.held[0]),
            active(-y, self.held[1]),
            active(-x, self.held[2]),
            active(x, self.held[3]),
        ];
        self.update(desired, buttons, dt, out);
    }

    /// Releases any held directions (e.g., on focus loss or switch to keyboard/mouse).
    pub fn release_all(&mut self, buttons: [u8; 4], out: &mut Vec<GamepadMovieEvent>) {
        self.update([false; 4], buttons, 0.0, out);
    }
}

/// Applies circular/radial deadzone scaling to an analog stick vector `(x, y)`.
pub fn apply_radial_deadzone(x: f32, y: f32, deadzone: f32) -> (f32, f32) {
    let mag = x.hypot(y);
    if mag <= deadzone || deadzone >= 1.0 {
        return (0.0, 0.0);
    }
    let scaled = ((mag - deadzone) / (1.0 - deadzone)).clamp(0.0, 1.0);
    let factor = scaled / mag;
    (x * factor, y * factor)
}

/// Which of the console's movies a scene with more than one plays ([`resolve_movie_stem`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleVariant {
    /// The inventory's scene is a loot window ([`super::tree::Tree::loot_window_up`]): `container`, not `inventory`.
    pub loot_window: bool,
    /// The loading screen shows the controller and what its buttons do: `load_controller`, not `load_town`.
    pub loading_controls: bool,
    /// What the names of the campaign's own movies start with ([`ControllerTreeState::campaign_prefix`]).
    pub campaign_prefix: std::sync::Arc<str>,
}

impl ConsoleVariant {
    pub fn of(tree: &super::tree::Tree) -> Self {
        Self {
            loot_window: tree.loot_window_up(),
            loading_controls: tree.loading_controls,
            campaign_prefix: tree.controller.campaign_prefix.clone(),
        }
    }
}

/// What the names of the console's files start with where they are installed (`tools/install_controller_ui.py`).
const CONSOLE_PREFIX: &str = "gp_";

/// The console's movies: the scene each is for, and its installed name in the main game. The two the PC has no file of
/// the name of keep their own.
const CONSOLE_MOVIES: &[(&str, &str)] = &[
    ("abilities", "gp_abilities"),
    ("bookback", "gp_bookback"),
    ("chanters", "gp_chanters"),
    ("characterrecord", "gp_characterrecord"),
    ("chargen", "gp_chargen"),
    ("conversation", "gp_conversation"),
    ("crafting", "gp_crafting"),
    ("credits", "gp_credits"),
    ("deathscreen", "gp_deathscreen"),
    ("fademap", "gp_fademap"),
    ("floatylayer", "gp_floatylayer"),
    ("guicommunityfeatures", "gp_guicommunityfeatures"),
    ("inventory", "gp_inventory"),
    ("inventory", LOOT_WINDOW_MOVIE),
    ("itemupgrade", "gp_itemupgrade"),
    ("journal", "gp_journal"),
    ("levelup", "gp_levelup"),
    ("load_light", "gp_load_light"),
    ("load_town", "gp_load_town"),
    ("load_town", LOADING_CONTROLS_MOVIE),
    ("mainmenu", "gp_mainmenu"),
    ("map", "gp_map"),
    ("minimap", "gp_minimap"),
    ("notifications", "gp_notifications"),
    ("optionsmenu", "gp_optionsmenu"),
    ("partypicker", "gp_partypicker"),
    ("popuplayer", "gp_popuplayer"),
    ("portraits", "gp_portraits"),
    ("prccontentmanager", "gp_prccontentmanager"),
    ("saveload", "gp_saveload"),
    ("savescreen", "gp_savescreen"),
    ("store", "gp_store"),
    ("tactics", "gp_tactics"),
    ("worldmap", "gp_worldmap"),
    ("battlemenu", "battlemenu"),
    ("radialquickbar", "radialquickbar"),
];
const LOOT_WINDOW_MOVIE: &str = "gp_container";
const LOADING_CONTROLS_MOVIE: &str = "gp_load_controller";

/// The installed names of every console movie the scene `logical` plays in the main game.
pub fn console_movie_stems(logical: &str) -> impl Iterator<Item = &'static str> {
    CONSOLE_MOVIES
        .iter()
        .filter(move |(scene, _)| *scene == logical)
        .map(|&(_, stem)| stem)
}

/// The installed name of a campaign's own version of the console movie `stem`: the console's `ep1_levelup` is
/// `gp_ep1_levelup`.
pub fn campaign_movie_stem(stem: &str, campaign_prefix: &str) -> String {
    let name = stem.strip_prefix(CONSOLE_PREFIX).unwrap_or(stem);
    format!("{CONSOLE_PREFIX}{campaign_prefix}{name}")
}

/// The main game's console movie `stem` is a campaign's version of (`gp_ep1_levelup` is `gp_levelup`), or `stem` itself.
pub fn main_game_movie_stem(stem: &str) -> &str {
    let known = |name: &str| {
        CONSOLE_MOVIES
            .iter()
            .map(|&(_, stem)| stem)
            .find(|main| main.strip_prefix(CONSOLE_PREFIX).unwrap_or(main) == name)
    };
    stem.strip_prefix(CONSOLE_PREFIX)
        .filter(|name| known(name).is_none())
        .and_then(|name| known(name.split_once('_')?.1))
        .unwrap_or(stem)
}

/// Resolves which `.gfx` / `.swf` stem to load for `logical`. With `use_console` it is the console movie of the
/// campaign being played, or the main game's where the campaign has none, or `logical` where neither is installed.
pub fn resolve_movie_stem(
    logical: &str,
    use_console: bool,
    variant: &ConsoleVariant,
    has_stem: impl Fn(&str) -> bool,
) -> String {
    let console = match logical {
        _ if !use_console => None,
        "inventory" if variant.loot_window => Some(LOOT_WINDOW_MOVIE),
        "load_town" if variant.loading_controls => Some(LOADING_CONTROLS_MOVIE),
        _ => console_movie_stems(logical).next(),
    };
    console
        .and_then(|stem| {
            let campaign = campaign_movie_stem(stem, &variant.campaign_prefix);
            [campaign, stem.to_owned()].into_iter().find(|stem| has_stem(stem))
        })
        .unwrap_or_else(|| logical.to_owned())
}

/// Whether `name` is a PC-only movie that must never open in [`UiMode::Console`].
///
/// In console mode: `battlemenu` + `radialquickbar` replace `quickbar`, `navbar`, and `armycontrol`
/// (console summons live inside `radialquickbar`'s `ArmyShapeshift_mc`), and console screens draw
/// their own embedded tooltips instead of `tooltips.gfx`.
pub fn is_pc_only_movie(name: &str) -> bool {
    matches!(name, "quickbar" | "navbar" | "armycontrol" | "tooltips")
}

/// Whether `name` is one of the console-only HUD movies (`battlemenu`, `radialquickbar`).
pub fn is_console_hud_movie(name: &str) -> bool {
    matches!(name, "battlemenu" | "radialquickbar")
}

/// Single authoritative gate determining whether logical movie `name` may open in `mode`.
pub fn movie_allowed_in_mode(name: &str, mode: UiMode) -> bool {
    match mode {
        UiMode::Pc => !is_console_hud_movie(name),
        UiMode::Console => !is_pc_only_movie(name),
    }
}

/// Whether logical movie `name` consumes console `Scaleform.Platform` (`"XBOX"` / `"PS3"`).
///
/// The front-end screens (`startmenu2`, `newgame`) are always the PC's movies, and the loading screens show
/// nothing by platform: these must always see `"PC"` so PC ActionScript (such as `startmenu2.gfx`'s `ModuleList.OnSynchronizeComplete`
/// `if (GUISystem.Platform != "PC") FocusManager.SetCurrentFocus(this)`, which auto-triggers Credits item 0) stays in
/// PC mode.
pub fn movie_uses_console_platform(name: &str) -> bool {
    !matches!(name, "startmenu2" | "newgame") && !name.starts_with("load_")
}

/// Resolves a `GUIPopupLayer.Examine*` token path, treating a non-empty `GUIPopupLayer.ExamineText`
/// written by `DAUtils.ShowGenericExamine` as an open examine window until `GUIPopupLayer.ClearExamine`.
pub fn examine_popup_path(tree: &crate::gui::tree::Tree, field: &str) -> Option<String> {
    let state = &tree.controller.examine;
    Some(match field {
        "ExamineWindowOpen" => {
            let generic_open = tree
                .written
                .get("GUIPopupLayer.ExamineText")
                .is_some_and(|s| !s.is_empty());
            u8::from(state.open || !state.text.is_empty() || generic_open).to_string()
        }
        "ExamineHeader" => state.header.clone(),
        "ExamineIcon" => state.icon.clone(),
        "ExamineText" => state.text.clone(),
        "ExamineValue" => state.value.clone(),
        "ExamineItem" => state.item_id.clone(),
        "ExamineToken" => state.token.clone(),
        "ExamineCompare" | "EnableCompare" => state.compare.clone(),
        "ExamineActionLabel" => state.action_label.clone(),
        "ExamineActionState" => state.action_state.to_string(),
        _ => return None,
    })
}

impl crate::gui::tree::Tree {
    /// Handles `GUIPopupLayer.ClearExamine` (`DAUtils.HideExamineWindow`): clears both structured examine state
    /// and any `GUIPopupLayer.Examine*` strings written via `SetValue`/`SetValueUnicode` so `gp_popuplayer.gfx`'s
    /// token observers close the examine/talent-details window cleanly.
    pub fn clear_examine_popup(&mut self) {
        self.controller.examine = ExaminePopupState::default();
        self.written.retain(|k, _| !k.starts_with("GUIPopupLayer.Examine"));
    }

    /// Handles `GUIPopupLayer.ShowItemExamine <itemId> [<compare> [<value>]]`: opens `gp_popuplayer.gfx`'s
    /// item examine window pointed at `GUIPopupLayer.ExamineItem`.
    pub fn show_item_examine(&mut self, item_id: u32, compare: bool, value: i32) {
        self.clear_examine_popup();
        self.controller.examine.open = true;
        self.controller.examine.item_id = item_id.to_string();
        self.controller.examine.token = "GUIPopupLayer.ExamineItem".into();
        self.controller.examine.compare = u8::from(compare).to_string();
        self.controller.examine.value = value.to_string();
    }
}

/// The PC's string for one the console's movies ask for and its talk table lacks: core_*.tlk has the console's numbers,
/// but where the text named the platform only a mark in its place (`<MadridSplit1/>`). Each is given the
/// table's own words for the same thing. The saving screen's two name a console, so they are the PC's too.
pub fn pc_string(id: u32) -> u32 {
    match id {
        // `Downloadable Content`: the download screen's title and the journal's tab.
        5_000_893 | 384_625 => 325_636,
        // The achievements screen's title.
        5_000_894 => 378_183,
        // The game menu's question before it quits to the start menu.
        5_000_579 => 325_620,
        // The battle menu's line while an action waits for its slot, and the abilities screen's: the PC's movies have no
        // battle menu, but its table has the line that says where the other slots are.
        5_000_734 | 5_000_358 => 5_000_500,
        // The options screen's header over the stick's settings: `Controller`.
        5_000_639 => 5_000_077,
        // `Saving content. Do not turn off your console or remove your storage device.`, and the PlayStation's: the PC
        // savescreen.gfx's `Saving game...`.
        5_000_230 | 5_000_595 => 336_213,
        _ => id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_consoles_marked_strings_are_the_tables_own_words() {
        assert_eq!(pc_string(5_000_893), 325_636);
        assert_eq!(pc_string(5_000_639), 5_000_077);
        // A string the table has is itself, and so is what one is replaced by.
        assert_eq!(pc_string(325_567), 325_567);
        for id in [
            5_000_893, 384_625, 5_000_894, 5_000_579, 5_000_734, 5_000_639, 5_000_358, 5_000_230, 5_000_595,
        ] {
            assert_ne!(pc_string(id), id);
            assert_eq!(pc_string(pc_string(id)), pc_string(id));
        }
    }

    #[test]
    fn a_texts_button_marks_are_named_for_the_controller_in_use() {
        let named = |glyphs: ControllerGlyphs, text: &str| glyphs.name_buttons(text.to_owned());
        let slots = "Press <RT/> to access three additional battle menu slots.";
        assert_eq!(
            named(ControllerGlyphs::Xbox, slots),
            "Press RT to access three additional battle menu slots."
        );
        assert_eq!(
            named(ControllerGlyphs::PlayStation, slots),
            "Press R2 to access three additional battle menu slots."
        );
        // Markup, and the marks the engine fills in itself, are left.
        let other = "<b>a < b</b><br/><FirstName/> <QuickSaveKey/> <A/>";
        assert_eq!(
            named(ControllerGlyphs::Xbox, other),
            "<b>a < b</b><br/><FirstName/> <QuickSaveKey/> A"
        );
    }

    #[test]
    fn default_controller_state_stays_in_pc_mode() {
        let state = ControllerTreeState::default();
        assert!(!state.active);
        assert!(!state.console_ui_active());
        assert_eq!(state.platform_name(), "PC");
    }

    #[test]
    fn platform_name_follows_glyphs_only_when_console_movies_exist() {
        let mut state = ControllerTreeState {
            active: true,
            console_movies_available: false,
            glyphs: ControllerGlyphs::Xbox,
            ..ControllerTreeState::default()
        };
        assert_eq!(state.platform_name(), "PC");
        state.console_movies_available = true;
        assert_eq!(state.platform_name(), "XBOX");
        state.glyphs = ControllerGlyphs::PlayStation;
        assert_eq!(state.platform_name(), "PS3");
    }

    #[test]
    fn direction_repeater_emits_press_repeat_and_release() {
        let mut rep = DirectionRepeater::default();
        let btns = [
            button_id::LEFT_THUMB_UP,
            button_id::LEFT_THUMB_DOWN,
            button_id::LEFT_THUMB_LEFT,
            button_id::LEFT_THUMB_RIGHT,
        ];
        let mut events = Vec::new();
        rep.update_stick(0.0, 0.8, btns, 0.016, &mut events);
        assert_eq!(events, [GamepadMovieEvent::pressed(button_id::LEFT_THUMB_UP)]);

        events.clear();
        rep.update_stick(0.0, 0.8, btns, 0.2, &mut events);
        assert!(events.is_empty());

        rep.update_stick(0.0, 0.8, btns, 0.2, &mut events);
        assert_eq!(events, [GamepadMovieEvent::repeat(button_id::LEFT_THUMB_UP)]);

        events.clear();
        rep.update_stick(0.0, 0.4, btns, 0.05, &mut events);
        assert!(events.is_empty(), "hysteresis holds above release threshold");

        rep.update_stick(0.0, 0.1, btns, 0.016, &mut events);
        assert_eq!(events, [GamepadMovieEvent::released(button_id::LEFT_THUMB_UP)]);
    }

    #[test]
    fn battle_menu_page_and_junk_items() {
        let mut state = ControllerTreeState::default();
        assert_eq!(state.quickslot_for_button(0), 0);
        assert_eq!(state.quickslot_for_button(2), 2);
        state.next_page();
        assert_eq!(state.radial_page, 1);
        assert_eq!(state.quickslot_for_button(0), 3);
        assert_eq!(state.quickslot_for_button(2), 5);
        state.prev_page();
        assert_eq!(state.radial_page, 0);

        state.junk_item(42);
        state.junk_item(100);
        assert!(state.junk_items.iter().eq(&[42, 100]));
        state.unjunk_item(42);
        assert!(state.junk_items.iter().eq(&[100]));
        state.prune_junk(|_| false);
        assert!(state.junk_items.is_empty());
    }

    #[test]
    fn radial_deadzone_zeroes_interior_and_normalizes_outer_ring() {
        assert_eq!(apply_radial_deadzone(0.1, 0.1, 0.24), (0.0, 0.0));
        let (x, y) = apply_radial_deadzone(1.0, 0.0, 0.25);
        assert!((x - 1.0).abs() < 1e-5 && y.abs() < 1e-5);
        let (x2, y2) = apply_radial_deadzone(0.625, 0.0, 0.25);
        assert!((x2 - 0.5).abs() < 1e-5 && y2.abs() < 1e-5);
    }

    #[test]
    fn preference_parsing_handles_aliases() {
        assert_eq!(ControllerPreference::parse("auto"), ControllerPreference::Auto);
        assert_eq!(ControllerPreference::parse("off"), ControllerPreference::Disabled);
        assert_eq!(
            ControllerPreference::parse("xbox"),
            ControllerPreference::ForceGamepad(ControllerGlyphs::Xbox)
        );
        assert_eq!(
            ControllerPreference::parse("ps3"),
            ControllerPreference::ForceGamepad(ControllerGlyphs::PlayStation)
        );
    }

    #[test]
    fn tree_exposes_console_tokens_and_swaps_hud_screens_in_gamepad_mode() {
        use crate::gui::tree::{Hud, IN_GAME, Member, Slot, Tree};

        let mut tree = Tree {
            front_end: IN_GAME,
            hud: Hud::Up,
            members: vec![Member::default()],
            slots: vec![
                Slot {
                    ability: 10001,
                    ..Slot::default()
                },
                Slot {
                    ability: 10002,
                    ..Slot::default()
                },
            ],
            ..Tree::default()
        };

        // PC mode by default: PC quickbar/navbar are open, console battlemenu/radialquickbar are closed.
        assert_eq!(tree.get("Scaleform.Platform").as_deref(), Some("PC"));
        assert!(tree.screen_open("quickbar"));
        assert!(tree.screen_open("navbar"));
        assert!(!tree.screen_open("battlemenu"));
        assert!(!tree.screen_open("radialquickbar"));

        // Switch to gamepad mode with console movies available.
        tree.controller.active = true;
        tree.controller.console_movies_available = true;
        tree.controller.glyphs = ControllerGlyphs::Xbox;
        tree.controller.analog.thumb_lx = 0.75;
        tree.controller.has_abilities = true;
        tree.controller.healing_potion_count = 4;
        tree.controller.radial_page = 1;

        assert_eq!(tree.get("Scaleform.Platform").as_deref(), Some("XBOX"));
        assert_eq!(tree.get("Scaleform.Gamepad_ThumbLX").as_deref(), Some("0.75"));
        assert_eq!(tree.get("GUI.RadialPage").as_deref(), Some("1"));
        assert_eq!(tree.get("GUI.HasAbilities").as_deref(), Some("1"));
        assert_eq!(tree.get("Party.HealingPotionCount").as_deref(), Some("4"));
        assert_eq!(tree.get("ClientOptions.GameOptions.RadialToggle").as_deref(), Some("0"));
        assert_eq!(tree.get("ClientOptions.GameOptions.PotionOption").as_deref(), Some("1"));
        tree.options.set("GameOptions.PotionOption", "0");
        tree.options.set("GameOptions.RadialToggle", "1");
        let _ = tree.options.commit_options_message();
        assert_eq!(tree.get("ClientOptions.GameOptions.PotionOption").as_deref(), Some("0"));
        assert_eq!(tree.get("ClientOptions.GameOptions.RadialToggle").as_deref(), Some("1"));
        assert_eq!(tree.get("Tutorials.DisableStart").as_deref(), Some("0"));
        assert_eq!(
            tree.get("GUI.SelectedChar.Stats.QuickSlots.0").as_deref(),
            Some("10001")
        );
        assert_eq!(
            tree.get("GUI.SelectedChar.Stats.QuickSlots.1").as_deref(),
            Some("10002")
        );

        // Generic examine popup opens when `ExamineText` is written and closes cleanly on `clear_examine_popup`.
        assert_eq!(tree.get("GUIPopupLayer.ExamineItem").as_deref(), Some("4294967295"));
        tree.written
            .insert("GUIPopupLayer.ExamineHeader".into(), "Shield Bash".into());
        tree.written
            .insert("GUIPopupLayer.ExamineText".into(), "Knocks target down.".into());
        assert_eq!(tree.get("GUIPopupLayer.ExamineWindowOpen").as_deref(), Some("1"));
        tree.clear_examine_popup();
        assert_eq!(tree.get("GUIPopupLayer.ExamineWindowOpen").as_deref(), Some("0"));
        assert_eq!(tree.get("GUIPopupLayer.ExamineText").as_deref(), Some(""));

        // Item examine sets `ExamineToken = GUIPopupLayer.ExamineItem` so `gp_popuplayer.gfx` resolves `.Name`/`.Icon`.
        tree.container = Some(crate::gui::views::ContainerView {
            items: vec![crate::gui::views::ItemView {
                id: 777,
                name: "Health Poultice".into(),
                icon: "ico_healing_salve".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        tree.show_item_examine(777, true, 120);
        assert_eq!(tree.get("GUIPopupLayer.ExamineWindowOpen").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIPopupLayer.ExamineItem").as_deref(), Some("777"));
        assert_eq!(
            tree.get("GUIPopupLayer.ExamineToken").as_deref(),
            Some("GUIPopupLayer.ExamineItem")
        );
        assert_eq!(tree.get("GUIPopupLayer.ExamineCompare").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIPopupLayer.ExamineValue").as_deref(), Some("120"));
        assert_eq!(
            tree.get("GUIPopupLayer.ExamineItem.Name").as_deref(),
            Some("Health Poultice")
        );
        assert_eq!(
            tree.get("GUIPopupLayer.ExamineItem.Icon").as_deref(),
            Some("ico_healing_salve")
        );
        tree.clear_examine_popup();
        assert_eq!(tree.get("GUIPopupLayer.ExamineItem").as_deref(), Some("4294967295"));
        assert_eq!(tree.get("GUIPopupLayer.ExamineToken").as_deref(), Some(""));

        assert!(!tree.screen_open("quickbar"));
        assert!(!tree.screen_open("navbar"));
        assert!(!tree.screen_open("armycontrol"));
        assert!(tree.screen_open("battlemenu"));
        assert!(!tree.screen_open("radialquickbar"));
        assert!(!tree.screen_open("tooltips"));
        assert_eq!(tree.controller.ui_mode(), UiMode::Console);

        // Opening the radial wheel shows `radialquickbar` while keeping PC tooltips suppressed.
        tree.controller.radial_open = true;
        assert!(tree.screen_open("radialquickbar"));

        // Sub-wheel slots `12..21` read from `radial_slots` and paginate in 10-slot pages (`Quickslot_1..10`).
        tree.controller.radial_category = radial_page::ABILITIES;
        tree.controller.radial_slots = (0..12)
            .map(|i| crate::gui::views::Slot {
                ability: 20_000 + i,
                name: format!("Spell {i}"),
                ..Default::default()
            })
            .collect();
        assert_eq!(
            tree.get("GUI.SelectedChar.Stats.QuickSlots.12").as_deref(),
            Some("20000")
        );
        assert_eq!(
            tree.get("GUI.SelectedChar.Stats.QuickSlots.12.AbilityTemplate.Name")
                .as_deref(),
            Some("Spell 0")
        );
        assert_eq!(
            tree.get("GUI.SelectedChar.Stats.QuickSlots.21").as_deref(),
            Some("20009")
        );
        assert_eq!(tree.get("GUI.NextRadialPage").as_deref(), Some("1"));
        assert_eq!(tree.get("GUI.PrevRadialPage").as_deref(), Some("0"));
        tree.controller.next_page();
        assert_eq!(
            tree.get("GUI.SelectedChar.Stats.QuickSlots.12").as_deref(),
            Some("20010")
        );
        assert_eq!(
            tree.get("GUI.SelectedChar.Stats.QuickSlots.13").as_deref(),
            Some("20011")
        );
        assert_eq!(tree.get("GUI.SelectedChar.Stats.QuickSlots.14").as_deref(), Some("0"));
        assert_eq!(tree.get("GUI.NextRadialPage").as_deref(), Some("0"));
        assert_eq!(tree.get("GUI.PrevRadialPage").as_deref(), Some("1"));
    }

    #[test]
    fn health_poultice_classification_and_selection_follow_potion_option() {
        assert_eq!(
            health_poultice_tier(200_010, consumable_base_item::HERBALISM, ""),
            Some(1)
        );
        assert_eq!(
            health_poultice_tier(200_012, consumable_base_item::HERBALISM, ""),
            Some(3)
        );
        assert_eq!(
            health_poultice_tier(300_015, consumable_base_item::HERBALISM, "ITEM_MASTER_HEALTH_POULTICE"),
            Some(5)
        );
        // Lyrium potions (200030) are Herbalism items, not health poultices.
        assert_eq!(
            health_poultice_tier(200_030, consumable_base_item::HERBALISM, "ITEM_LESSER_LYRIUM_POTION"),
            None
        );
        assert_eq!(
            consumable_radial_category(consumable_base_item::HERBALISM, Some(14)),
            Some(radial_page::POTIONS)
        );
        assert_eq!(
            consumable_radial_category(consumable_base_item::POISON, Some(14)),
            Some(radial_page::POISONS)
        );
        assert_eq!(
            consumable_radial_category(consumable_base_item::TRAP, Some(14)),
            Some(radial_page::TRAPS)
        );
        assert_eq!(
            consumable_radial_category(39, Some(ability_category::GUI_TYPE_PLOT)),
            Some(radial_page::PLOT)
        );

        let candidates = [
            (
                10,
                200_010,
                health_poultice_tier(200_010, consumable_base_item::HERBALISM, "").unwrap(),
                100,
            ),
            (
                20,
                200_012,
                health_poultice_tier(200_012, consumable_base_item::HERBALISM, "").unwrap(),
                500,
            ),
            (
                30,
                300_015,
                health_poultice_tier(300_015, consumable_base_item::HERBALISM, "ITEM_MASTER_HEALTH_POULTICE").unwrap(),
                2000,
            ),
        ];
        // PotionOption = 0 ("Use Weakest Poultice"): always picks Lesser even when badly hurt.
        assert_eq!(
            select_best_health_poultice(&candidates, 180.0, 200.0, false),
            Some((10, 200_010))
        );
        // PotionOption = 1 ("Use Most Appropriate"): small wound -> Lesser; medium -> Greater; critical -> Master.
        assert_eq!(
            select_best_health_poultice(&candidates, 30.0, 200.0, true),
            Some((10, 200_010))
        );
        assert_eq!(
            select_best_health_poultice(&candidates, 100.0, 200.0, true),
            Some((20, 200_012))
        );
        assert_eq!(
            select_best_health_poultice(&candidates, 185.0, 200.0, true),
            Some((30, 300_015))
        );
    }

    /// The console movie played: the campaign's own, else the main game's, else the PC's.
    #[test]
    fn a_campaign_plays_its_own_console_movies_and_the_main_games_for_the_rest() {
        let installed = [
            "gp_levelup",
            "gp_ep1_levelup",
            "gp_inventory",
            "gp_container",
            "gp_load_controller",
            "radialquickbar",
            "gp_ep1_radialquickbar",
        ];
        let play = |logical: &str, console: bool, prefix: &str, second: bool| {
            let variant = ConsoleVariant {
                loot_window: second,
                loading_controls: second,
                campaign_prefix: prefix.into(),
            };
            resolve_movie_stem(logical, console, &variant, |stem| installed.contains(&stem))
        };
        assert_eq!(play("levelup", true, "ep1_", false), "gp_ep1_levelup");
        assert_eq!(play("levelup", true, "", false), "gp_levelup");
        assert_eq!(play("levelup", true, "drk_", false), "gp_levelup");
        assert_eq!(play("levelup", false, "ep1_", false), "levelup");
        assert_eq!(play("radialquickbar", true, "ep1_", false), "gp_ep1_radialquickbar");
        assert_eq!(play("radialquickbar", true, "", false), "radialquickbar");
        assert_eq!(play("inventory", true, "ep1_", false), "gp_inventory");
        assert_eq!(play("inventory", true, "ep1_", true), "gp_container");
        assert_eq!(play("load_town", true, "ep1_", true), "gp_load_controller");
        assert_eq!(play("store", true, "ep1_", false), "store");
        assert_eq!(play("quickbar", true, "ep1_", false), "quickbar");
        assert_eq!(play("startmenu2", true, "ep1_", false), "startmenu2");
        assert_eq!(play("inventory", false, "", true), "inventory");
    }

    #[test]
    fn a_campaigns_movie_is_known_by_the_main_games() {
        for (stem, main) in [
            ("gp_ep1_levelup", "gp_levelup"),
            ("gp_gib_radialquickbar", "radialquickbar"),
            ("gp_levelup", "gp_levelup"),
            ("gp_load_town", "gp_load_town"),
            ("battlemenu", "battlemenu"),
            ("levelup", "levelup"),
            ("gp_of_a_mod", "gp_of_a_mod"),
        ] {
            assert_eq!(main_game_movie_stem(stem), main, "{stem}");
        }
    }

    #[test]
    fn front_end_and_loading_movies_stay_on_pc_platform() {
        for pc_movie in ["startmenu2", "newgame", "load_town", "load_light"] {
            assert!(!movie_uses_console_platform(pc_movie), "{pc_movie}");
        }
        for console_movie in [
            "inventory",
            "journal",
            "chargen",
            "credits",
            "saveload",
            "battlemenu",
            "radialquickbar",
            "portraits",
        ] {
            assert!(movie_uses_console_platform(console_movie), "{console_movie}");
        }
    }
}
