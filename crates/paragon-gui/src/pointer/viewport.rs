//! Viewport rectangle mapping (`MouseToViewport` 0x00510850), move-target clamping (`GuiMovie::SendMouseMove`
//! 0x00518860), and viewport change tracking (`GUISystem::HasViewportChanged` 0x00523A80).

use super::STATE_FINISHED;

/// The point GFx is given to let every rollover go: the constant at 0x00AF56E4 (-999.0f), on both axes.
pub const OFF_SCREEN: (i32, i32) = (-999, -999);

/// The pointer outside the viewport (`MouseToViewport`'s answer).
pub const OUTSIDE: (i32, i32) = (-1, -1);

/// The renderer record `MouseToViewport` reads through the graphics' slot 0xC8: the enabled byte (+0x24) and the
/// rectangle (+0x28 left, +0x2C top, +0x30 width, +0x34 height).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub enabled: bool,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// `MouseToViewport` 0x00510850: the raw pointer in the viewport's coordinates, or `OUTSIDE` when it is not in the
/// rectangle. With no record, or one not enabled, the raw pair is the answer. The exe's tests, which are kept as they
/// are: x against the left side only (0x00510893), then y against left + width (0x0051089F, the width added to the
/// left), the top (0x005108A6) and top + height (0x005108B1).
pub fn mouse_to_viewport(raw: (i32, i32), viewport: Option<Viewport>) -> (i32, i32) {
    let Some(v) = viewport.filter(|v| v.enabled) else {
        return raw;
    };
    let (x, y) = raw;
    if x < v.left || y > v.width + v.left || y < v.top || y > v.height + v.top {
        return OUTSIDE;
    }
    (x - v.left, y - v.top)
}

/// `GuiMovie::SendMouseMove` 0x00518860: where the move goes (the off-screen point is sent at 0x005188FD). The
/// pointer's own point when `inside` is set, the movie's state is not 1 (finished) and neither coordinate is -1
/// (0x00518890, 0x00518895, 0x005188A0, 0x005188A8); otherwise `OFF_SCREEN`.
pub fn mouse_move_target(point: (i32, i32), inside: bool, state: u8) -> (i32, i32) {
    if !inside || state == STATE_FINISHED || point.0 == -1 || point.1 == -1 {
        OFF_SCREEN
    } else {
        point
    }
}

/// The graphics' rectangle and fullscreen byte `GUISystem::HasViewportChanged` 0x00523A80 keeps (+0xF0..+0xFC, +0x100).
#[derive(Debug)]
pub struct ViewportCache {
    rect: [i32; 4],
    fullscreen: bool,
}

impl ViewportCache {
    /// `GUI::GUISystem::GUISystem` 0x00524240: the cache as the system's constructor leaves it, the screen's rectangle
    /// the GUI manager gives then (`GUIManager::GetScreenRect` 0x00522BB0 into +0xF0, the call at 0x00524374) and the
    /// fullscreen byte +0x100 clear (0x00524384), whatever the window's mode. So the first `changed` reports a change
    /// only when the screen has changed since, or the window is fullscreen.
    pub fn gui_system(screen_rect: [i32; 4]) -> Self {
        Self {
            rect: screen_rect,
            fullscreen: false,
        }
    }

    /// Whether the screen rectangle or the fullscreen flag differs from the last call's (0x00523AAF to 0x00523ADB);
    /// both are stored as they are now.
    pub fn changed(&mut self, rect: [i32; 4], fullscreen: bool) -> bool {
        let changed = self.rect != rect || self.fullscreen != fullscreen;
        self.rect = rect;
        self.fullscreen = fullscreen;
        changed
    }
}
