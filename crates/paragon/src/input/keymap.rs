//! The game's key bindings, as the engine keeps them (`Eclipse::GroupedInputMappings`; DAOLib dev/GUI.md "gui3c" and
//! dev/CAMERA.md "The controls"), read in the GOG exe for the input audit:
//!
//! - **The actions** are registered by name in `Input::RegisterActions` (0x006E30D0): the 50 of the options' Controls tab
//!   and two more, `PerformPrimaryAction` and `PerformSecondaryAction`, given in code (0x006E2FD0, the act button and
//!   Shift with it; controls.rs). Each action is mapped to messages, a press's (flag 0x20000) or a release's (0x10000):
//!   `TogglePause` to `UserTogglePauseMessage` on the press (0x006E5D25), `QuickSave` to `SaveGameMessage -1 2`,
//!   `QuickLoad` to `LoadGameMessage -1 2`, `HighlightObjects` to `EnableObjectGlowMessage` on the press and
//!   `DisableObjectGlowMessage` on the release (and the GUI's `ShowAllGuiLabelsMessage 1`/`0`), `SwapWeaponSets` to
//!   `InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet`, `ActivateQuickslot<n>` to `InvokeCallbackMessage
//!   Quickbar Quickbar.ActivateQuickslot <n>`, `HideMainInterface` to `ToggleMainInterfaceMessage`, the `Toggle<Screen>`
//!   actions to `ToggleFullScreenGUIMessage <Screen>`; the movement and camera actions are polled inputs (2 to 27, as
//!   `CameraControllerBase::ReadInput` 0x007EDC60 and the steering 0x00763A00 read them).
//! - **The keys** are `keymap.gda`'s (table 292: `<Action>_0` the primary, `_1` the secondary, the en-us column the key as
//!   an ini name, `Keyboard::Button_Space`, `Shift+Keyboard::Button_F1`), with the player's
//!   `Settings\KeyBindings.ini` over them (`[Key Bindings]`, `<Action>_<n>=Shift + Keyboard::Button_F1`, `(UNASSIGNED)`
//!   for none; written by 0x00895AD0). INFERRED (#169): that the ini overrides the table (the loader was not followed;
//!   DAOLib dev/GUI.md says the same).
//! - **Which mode takes them** (`Input::RegisterInputMessages` 0x006DC900): the explore and combat modes
//!   (`GameModeExplore`, `GameModeCombat`) both allow the pause, the screens, the quickslots, the weapon swap, the glow,
//!   the main interface's toggle, run/walk, the quickload and the polled movement and camera inputs; the quicksave
//!   (`SaveGameMessage -1 2`) is the explore mode's alone. A conversation, a cutscene, a movie or a screen is another
//!   mode, with its own few bindings.
//!
//! INFERRED (#169): a binding matches only with exactly its modifiers held (Shift+F1 is the inclusive select, F1 alone
//! the plain one, and the table binds MoveCameraLeft to both A and Shift+A, which an "extra modifiers ignored" rule
//! would not need); the dispatch that compares the event's key word with the mapping was not read. The ini key names
//! beyond those the table and the player's file use (taken from DirectInput's DIK_ names) are inferred too. Not
//! ported: `Screenshot` and `OpenConsole`. `HighlightObjects`' glow is glow.rs's (#339).

use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use std::collections::HashMap;

/// A key, a mouse button or a wheel notch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Key(KeyCode),
    Mouse(MouseButton),
    WheelUp,
    WheelDown,
}

/// A device with the modifiers held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub device: Device,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Binding {
    /// An ini name (`Shift+Keyboard::Button_F1`, `Control + Keyboard::Button_A`, `Mouse::MiddleClick`); none for an
    /// empty one, `(UNASSIGNED)` or a name not known.
    pub fn parse(ini: &str) -> Option<Self> {
        let (mut shift, mut ctrl, mut alt) = (false, false, false);
        let mut rest = ini.trim();
        loop {
            let (prefix, flag) = if rest.starts_with("Shift") {
                ("Shift", &mut shift)
            } else if rest.starts_with("Control") {
                ("Control", &mut ctrl)
            } else if rest.starts_with("Alt") {
                ("Alt", &mut alt)
            } else {
                break;
            };
            // The table writes `Shift+`, the ini `Shift + ` (0x00B30F44, 0x00B30F1C, 0x00B30F34).
            let Some(after) = rest[prefix.len()..].trim_start().strip_prefix('+') else {
                break;
            };
            *flag = true;
            rest = after.trim_start();
        }
        let device = if let Some(button) = rest.strip_prefix("Keyboard::Button_") {
            Device::Key(key_of(button)?)
        } else {
            match rest {
                "Mouse::LeftClick" => Device::Mouse(MouseButton::Left),
                "Mouse::RightClick" => Device::Mouse(MouseButton::Right),
                "Mouse::MiddleClick" => Device::Mouse(MouseButton::Middle),
                "Mouse::WheelUp" => Device::WheelUp,
                "Mouse::WheelDown" => Device::WheelDown,
                _ => return None,
            }
        };
        Some(Self {
            device,
            shift,
            ctrl,
            alt,
        })
    }
}

/// A keyboard ini name's key (the part after `Keyboard::Button_`).
fn key_of(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    const FUNCTIONS: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    const PAD: [KeyCode; 10] = [
        Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    ];
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_uppercase() {
            return Some(LETTERS[(c as u8 - b'A') as usize]);
        }
        if c.is_ascii_digit() {
            return Some(DIGITS[(c as u8 - b'0') as usize]);
        }
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<usize>().ok())
        && (1..=12).contains(&n)
    {
        return Some(FUNCTIONS[n - 1]);
    }
    if let Some(n) = name.strip_prefix("Numpad").and_then(|n| n.parse::<usize>().ok())
        && n < 10
    {
        return Some(PAD[n]);
    }
    Some(match name {
        "Space" => Space,
        "Tab" => Tab,
        "Escape" => Escape,
        "Return" => Enter,
        "Back" => Backspace,
        "Equals" => Equal,
        "Minus" => Minus,
        "Slash" => Slash,
        "Backslash" => Backslash,
        "Grave" => Backquote,
        "Semicolon" => Semicolon,
        "Apostrophe" => Quote,
        "Comma" => Comma,
        "Period" => Period,
        "LBracket" => BracketLeft,
        "RBracket" => BracketRight,
        "Divide" => NumpadDivide,
        "Multiply" => NumpadMultiply,
        "Subtract" => NumpadSubtract,
        "Add" => NumpadAdd,
        "Decimal" => NumpadDecimal,
        "NumpadEnter" => NumpadEnter,
        "Up" => ArrowUp,
        "Down" => ArrowDown,
        "Left" => ArrowLeft,
        "Right" => ArrowRight,
        "Prior" => PageUp,
        "Next" => PageDown,
        "Home" => Home,
        "End" => End,
        "Insert" => Insert,
        "Delete" => Delete,
        "Sysrq" => PrintScreen,
        "Pause" => Pause,
        "Capital" => CapsLock,
        _ => return None,
    })
}

/// The bindings by action: the primary and the secondary.
#[derive(Resource, Clone, Debug, Default)]
pub struct KeyMap(pub HashMap<String, [Option<Binding>; 2]>);

/// The keyboard, the buttons and the wheel this frame, for matching a binding.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Inputs<'w> {
    pub keys: Res<'w, ButtonInput<KeyCode>>,
    pub mouse: Res<'w, ButtonInput<MouseButton>>,
    pub scroll: Res<'w, AccumulatedMouseScroll>,
    pub map: Res<'w, KeyMap>,
}

/// The modifiers held: Shift, Control, Alt.
pub fn modifiers(keys: &ButtonInput<KeyCode>) -> (bool, bool, bool) {
    (
        keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
        keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
        keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]),
    )
}

/// How a binding is asked about.
#[derive(Clone, Copy)]
enum Edge {
    Held,
    Pressed,
}

impl KeyMap {
    /// keymap.gda's bindings, and the player's KeyBindings.ini over them.
    pub fn load(install: &daolib_sys::Index) -> Self {
        let mut map = Self::default();
        for row in install.worksheet_rows(292).unwrap_or_default() {
            let text = |column: &str| {
                install
                    .worksheet_cell(292, row, column)
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
                    .unwrap_or_default()
            };
            map.set(&text("Label"), &text("en-us"));
        }
        if let Some(ini) =
            crate::ui::options::settings_file("KeyBindings.ini").and_then(|p| std::fs::read_to_string(p).ok())
        {
            let mut section = String::new();
            for line in ini.lines().map(str::trim) {
                if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                    section = name.to_owned();
                } else if section == "Key Bindings"
                    && let Some((label, key)) = line.split_once('=')
                {
                    map.set(label.trim(), key);
                }
            }
        }
        map
    }

    /// `<Action>_<n>` bound to an ini name (none for `(UNASSIGNED)` or an empty one).
    fn set(&mut self, label: &str, key: &str) {
        if let Some((action, slot)) = label.rsplit_once('_')
            && let Ok(slot) = slot.parse::<usize>()
            && slot < 2
        {
            self.0.entry(action.to_owned()).or_default()[slot] = Binding::parse(key);
        }
    }

    /// The bindings of an action.
    pub fn of(&self, action: &str) -> impl Iterator<Item = Binding> + '_ {
        self.0.get(action).into_iter().flatten().flatten().copied()
    }

    /// The action's key went down this frame, for a system that has the world (the wheel not counted).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))] // the quicksave's (gui.rs `saving_scene`)
    pub fn pressed(&self, action: &str, keys: &ButtonInput<KeyCode>, mouse: &ButtonInput<MouseButton>) -> bool {
        self.asks(action, Edge::Pressed, keys, mouse, 0.0)
    }

    fn asks(
        &self,
        action: &str,
        edge: Edge,
        keys: &ButtonInput<KeyCode>,
        mouse: &ButtonInput<MouseButton>,
        wheel: f32,
    ) -> bool {
        let held = modifiers(keys);
        self.of(action).any(|b| {
            (b.shift, b.ctrl, b.alt) == held
                && match (b.device, edge) {
                    (Device::Key(k), Edge::Held) => keys.pressed(k),
                    (Device::Key(k), Edge::Pressed) => keys.just_pressed(k),
                    (Device::Mouse(m), Edge::Held) => mouse.pressed(m),
                    (Device::Mouse(m), Edge::Pressed) => mouse.just_pressed(m),
                    (Device::WheelUp, Edge::Pressed) => wheel > 0.0,
                    (Device::WheelDown, Edge::Pressed) => wheel < 0.0,
                    _ => false,
                }
        })
    }
}

impl Inputs<'_> {
    /// The wheel's notches this frame, away from the player positive (a wheel that gives pixels counts one a frame).
    pub fn notches(&self) -> f32 {
        match self.scroll.unit {
            MouseScrollUnit::Line => self.scroll.delta.y.round(),
            MouseScrollUnit::Pixel => self.scroll.delta.y.signum(),
        }
    }

    /// The action's key held (a polled input).
    pub fn held(&self, action: &str) -> bool {
        self.map.asks(action, Edge::Held, &self.keys, &self.mouse, 0.0)
    }

    /// The action's key went down this frame (a press's message, flag 0x20000).
    pub fn pressed(&self, action: &str) -> bool {
        self.map
            .asks(action, Edge::Pressed, &self.keys, &self.mouse, self.notches())
    }
}

/// The explore and combat modes (GM_EXPLORE 0, GM_COMBAT 1), whose input contexts take the game's own keys
/// (`RegisterInputMessages` 0x006DC900): not a conversation, a cutscene, a movie, a screen or the start menu.
pub fn in_play(world: &paragon_script::World) -> bool {
    matches!(world.interface.game_mode, 0 | 1)
}

pub struct KeyMapPlugin;

impl Plugin for KeyMapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<KeyMap>().add_systems(Update, user_pause);
    }
}

/// `TogglePause`'s press (Space): `UserTogglePauseMessage` (`GameModeController::HandleMessage` 0x006403C0) calls
/// `CClientExoApp::SetPaused(!paused, user)` (0x005D6740), one flag for the game whoever paused, so the game's clock
/// stops or goes on (the pause's sound event, `OnGamePause`, is ducking.rs's). In the explore and combat modes only.
/// Not kept (#169): SetPaused's refusal to unpause while a training tutorial waits (module +0x498, its +0x88 set and its
/// event +0x9C not 0x42D), which refreshes the tutorial's box instead (0x006931E0): Paragon has no training tutorial.
fn user_pause(input: Inputs, world: Res<crate::scripting::ScriptWorld>, mut time: ResMut<Time<Virtual>>) {
    if !in_play(&world.0) || !input.pressed("TogglePause") {
        return;
    }
    if time.is_paused() {
        time.unpause();
    } else {
        time.pause();
    }
    info!("user pause: {}", time.is_paused());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_and_the_ini_names_are_read() {
        let b = |s| Binding::parse(s);
        assert_eq!(
            b("Keyboard::Button_Space"),
            Some(Binding {
                device: Device::Key(KeyCode::Space),
                shift: false,
                ctrl: false,
                alt: false
            })
        );
        let shift_f1 = b("Shift+Keyboard::Button_F1").unwrap();
        assert_eq!(shift_f1, b("Shift + Keyboard::Button_F1").unwrap());
        assert!(shift_f1.shift && !shift_f1.ctrl && shift_f1.device == Device::Key(KeyCode::F1));
        let ctrl_a = b("Control + Keyboard::Button_A").unwrap();
        assert!(ctrl_a.ctrl && ctrl_a.device == Device::Key(KeyCode::KeyA));
        assert!(b("Alt+Keyboard::Button_Z").unwrap().alt);
        assert_eq!(
            b("Keyboard::Button_Divide").unwrap().device,
            Device::Key(KeyCode::NumpadDivide)
        );
        assert_eq!(
            b("Keyboard::Button_Next").unwrap().device,
            Device::Key(KeyCode::PageDown)
        );
        assert_eq!(b("Keyboard::Button_0").unwrap().device, Device::Key(KeyCode::Digit0));
        assert_eq!(
            b("Mouse::MiddleClick").unwrap().device,
            Device::Mouse(MouseButton::Middle)
        );
        assert_eq!(b("Mouse::WheelUp").unwrap().device, Device::WheelUp);
        assert_eq!(b("(UNASSIGNED)"), None);
        assert_eq!(b(""), None);
    }

    #[test]
    fn a_binding_matches_with_exactly_its_modifiers() {
        let mut map = KeyMap::default();
        map.set("SelectPartyMember1_0", "Keyboard::Button_F1");
        map.set("SelectPartyMember1Inclusive_0", "Shift+Keyboard::Button_F1");
        map.set("TogglePause_1", "(UNASSIGNED)");
        let mut keys = ButtonInput::<KeyCode>::default();
        let mouse = ButtonInput::<MouseButton>::default();
        keys.press(KeyCode::F1);
        assert!(map.asks("SelectPartyMember1", Edge::Pressed, &keys, &mouse, 0.0));
        assert!(!map.asks("SelectPartyMember1Inclusive", Edge::Pressed, &keys, &mouse, 0.0));
        keys.press(KeyCode::ShiftLeft);
        assert!(!map.asks("SelectPartyMember1", Edge::Held, &keys, &mouse, 0.0));
        assert!(map.asks("SelectPartyMember1Inclusive", Edge::Held, &keys, &mouse, 0.0));
        assert!(!map.asks("TogglePause", Edge::Held, &keys, &mouse, 0.0));
    }
}
