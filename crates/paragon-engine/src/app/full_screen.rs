//! How full screen covers the display (#667): a borderless window over it, the default, or exclusive full screen at a
//! display mode of its own, as the exe's Direct3D 9 device has. `[Launcher] BorderlessFullScreen` in `paragon.ini`,
//! set in the launcher and on the in-game Video tab.

use bevy::prelude::*;
use paragon_types::options::{KEY_BORDERLESS, borderless_from_ini, borderless_ini_value};

use crate::mods::launcher_option::{Drafted, LauncherOption};
use crate::mods::native_options::read_launcher_value;
use crate::settings::Settings;

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FullScreenStyle {
    /// The player's choice.
    borderless: Drafted<bool>,
    /// The window system has no exclusive full screen: Wayland, where winit ignores a request for it.
    borderless_only: bool,
}

impl Default for FullScreenStyle {
    fn default() -> Self {
        Self::new(Self::DEFAULT)
    }
}

impl FullScreenStyle {
    pub const fn new(borderless: bool) -> Self {
        Self {
            borderless: Drafted::new(borderless),
            borderless_only: false,
        }
    }

    pub fn from_settings(settings: &Settings) -> Self {
        let raw = read_launcher_value(settings.options_file.as_deref(), KEY_BORDERLESS);
        Self::new(borderless_from_ini(raw.as_deref()))
    }

    /// Whether full screen is to be a borderless window here.
    pub const fn borderless(self) -> bool {
        self.borderless.saved() || self.borderless_only
    }
}

impl LauncherOption for FullScreenStyle {
    type Value = bool;
    const KEY: &'static str = KEY_BORDERLESS;
    const DEFAULT: bool = true;

    fn value(&self) -> &Drafted<bool> {
        &self.borderless
    }

    fn value_mut(&mut self) -> &mut Drafted<bool> {
        &mut self.borderless
    }

    fn token(borderless: bool) -> String {
        u8::from(borderless).to_string()
    }

    fn parse_token(raw: &str) -> Option<bool> {
        Some(borderless_from_ini(Some(raw)))
    }

    fn ini_value(borderless: bool) -> Option<String> {
        borderless_ini_value(borderless).map(str::to_owned)
    }
}

/// Marks the style [`FullScreenStyle::borderless_only`] on a Wayland window, before the start's display mode is set.
#[cfg(target_os = "linux")]
pub(super) fn keep_wayland_borderless(
    primary: Query<
        &bevy::window::RawHandleWrapper,
        (With<bevy::window::PrimaryWindow>, Added<bevy::window::RawHandleWrapper>),
    >,
    mut style: ResMut<FullScreenStyle>,
) {
    if let Ok(handle) = primary.single() {
        style.borderless_only = matches!(handle.get_window_handle(), wgpu::rwh::RawWindowHandle::Wayland(_));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_system_without_exclusive_full_screen_keeps_the_players_choice() {
        let style = FullScreenStyle {
            borderless_only: true,
            ..FullScreenStyle::new(false)
        };
        assert!(style.borderless());
        assert!(!style.value().saved());
    }
}
