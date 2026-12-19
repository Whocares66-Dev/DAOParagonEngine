//! The platform's cursor clip (`Eclipse::PlatformWin32`): the window's cursor confined to the client area or let go,
//! across the window's messages, and which edge of the window the cursor is at; where the main window is placed, and
//! the window its device asks for (windowed, or exclusive full screen at a mode of the display), and an exclusive
//! device lost to the app's deactivation and reset at its reactivation. The host gives it the window's events and the
//! display's modes and applies its answers.

mod display;

#[cfg(test)]
mod cursor_tests;
#[cfg(test)]
mod display_tests;

pub use display::{
    DeviceWindow, ExclusiveDevice, ExclusiveFocus, LEAST_WINDOWED_SIDE, WindowedSize, device_window,
    make_window_position,
};

/// What the platform does to the window's cursor clip: `ClipCursor` of the client area (winit's Confined) or
/// `ClipCursor(NULL)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorClip {
    Confined,
    None,
}

/// The platform's cursor clip state (`Eclipse::PlatformWin32`): `full_screen`, the +0x5F byte that `CreateMainWindow`
/// (0x00416760, 0x00416854) copies from the client options' +0x410, `VideoOptions.FullScreen` (its name given at
/// `CClientOptions::CClientOptions` 0x005E7DD0), and that each display mode change writes again
/// (`SetPendingDisplayMode` 0x00413D70); `clipped`, the +0x5D byte that `ClipCursorToWindow` (0x00413900) sets
/// and `UnclipCursor` (0x004139A0) clears. The cursor held by the orbit (the platform's +0x5E, set by slot 13
/// 0x00414630) is the camera's `cursor_held`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub full_screen: bool,
    pub clipped: bool,
}

impl Platform {
    /// `Eclipse::PlatformWin32::ClipCursorToWindow` (0x00413900, the platform's vtable +0x2C): the cursor clipped to
    /// the window's client area (the window's rect less half the width's border on each side and below, and the
    /// client's height above that, 0x00413927-0x00413959: winit's Confined), unless the cursor is held, when the clip
    /// is kept for the hold's release in place of being applied (+0x5E, 0x0041395B: +0x34 to +0x40 written). The clip
    /// is marked set either way (+0x5D). The grab mode to apply, if any.
    pub fn clip_cursor_to_window(&mut self, held: bool) -> Option<CursorClip> {
        self.clipped = true;
        (!held).then_some(CursorClip::Confined)
    }

    /// `Eclipse::PlatformWin32::UnclipCursor` (0x004139A0, the platform's vtable +0x30): a clip of the platform's own
    /// (+0x5D) is let go (`ClipCursor(NULL)`) unless the cursor is held (+0x5E), and marked gone either way; with none,
    /// nothing. The grab mode to apply, if any.
    pub fn unclip_cursor(&mut self, held: bool) -> Option<CursorClip> {
        if !self.clipped {
            return None;
        }
        self.clipped = false;
        (!held).then_some(CursorClip::None)
    }

    /// `Eclipse::PlatformWin32::HoldCursor` (0x00414630, the platform's vtable +0x34): the orbit's hold (+0x5E) taken.
    /// Already held, nothing (0x00414636-0x0041463A). Else the cursor is clipped to the 1 x 1 rect at its place
    /// (`ClipCursor`, 0x004146A8-0x004146C3), the raw input device's point is written -1, -1 (`SetHeldCursorPoint`
    /// 0x0087DF00, 0x004146C9-0x004146E7: [`crate::input::bindings::held_cursor_point`] answers that from `held`), the
    /// cursor is hidden (`ShowCursor(FALSE)`, 0x004146EC) and the hold marked (0x004146F4). Whether the hold was taken
    /// here: the cursor is to be hidden and clipped where it is exactly then.
    ///
    /// Left to the window: the rect's place (0x00414640-0x004146A6, the device's client point moved to the screen by
    /// the window's rect, half its width's border and the client's height) is the cursor's own, which the window's lock
    /// keeps without the arithmetic; and the clip read into +0x34 (`GetClipCursor`, 0x00414663) is only read back by
    /// [`Self::release_cursor`] under the platform's own clip (+0x5D), where it is the client area.
    pub fn hold_cursor(&self, held: &mut bool) -> bool {
        !std::mem::replace(held, true)
    }

    /// `Eclipse::PlatformWin32::ReleaseCursor` (0x00414700, the platform's vtable +0x38): the orbit's hold (+0x5E) let
    /// go. With the platform's own clip set (+0x5D) the clip kept for the hold (+0x34: the client area, which
    /// `HoldCursor` 0x00414630 read with GetClipCursor or `ClipCursorToWindow` wrote while held) is given back, else
    /// none (0x00414709-0x00414717); the cursor is shown and the hold cleared (0x00414737-0x0041473F). Not held,
    /// nothing (0x00414703). The grab mode to apply, if any: the cursor is shown exactly when one is returned.
    ///
    /// Left to the window: the raw input device's point written back from +0x94, the last WM_MOUSEMOVE client point
    /// (`SetHeldCursorPoint` 0x0087DF00 on the device `Input::DeviceStates::Get` 0x00402C30 and `GetRawInputDevice`
    /// 0x004145A0 find, 0x0041471D-0x00414732). The window's cursor is that point, and
    /// [`crate::input::bindings::held_cursor_point`] answers it again once `held` is clear, so no copy is kept here.
    pub fn release_cursor(&self, held: &mut bool) -> Option<CursorClip> {
        std::mem::take(held).then_some(if self.clipped {
            CursorClip::Confined
        } else {
            CursorClip::None
        })
    }

    /// The cursor's part of `PumpMessages` (0x004147B0): the window's clip made again each frame when the platform is
    /// full screen (+0x5F set: vtable +0x2C, [`Self::clip_cursor_to_window`]), let go when it is not (+0x30,
    /// [`Self::unclip_cursor`]), 0x004147CB-0x004147DD.
    pub fn pump_cursor(&mut self, held: bool) -> Option<CursorClip> {
        if self.full_screen {
            self.clip_cursor_to_window(held)
        } else {
            self.unclip_cursor(held)
        }
    }

    /// The cursor's part of `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970), the window procedure, for
    /// `message`. `held` is the orbit's hold (+0x5E), let go here when the window is deactivated. The grab mode to
    /// apply, if any.
    ///
    /// - WM_MOVE (3), WM_SIZE (5) and WM_SETFOCUS (7): the cursor clipped to the window when full screen (+0x5F, vtable
    ///   +0x2C, 0x00414B70-0x00414B81), else nothing. WM_CREATE (1) shares the case and does nothing: it comes from
    ///   inside `MakeWindow`, before `CreateMainWindow` copies the option to +0x5F (0x00416854).
    /// - WM_ACTIVATE (6) to active: the same, the client options being there (0x00414A47-0x00414A5D, always here).
    /// - WM_ACTIVATE to inactive (wParam 0): the hold let go (vtable +0x38, `ReleaseCursor` 0x00414700, 0x00414A1D),
    ///   then the platform's clip let go (+0x30, `UnclipCursor` 0x004139A0, 0x00414A26).
    /// - WM_KILLFOCUS (8): the platform's clip let go (+0x30, 0x00414B8A).
    pub fn on_window_message(&mut self, message: WindowMessage, held: &mut bool) -> Option<CursorClip> {
        match message {
            WindowMessage::Move | WindowMessage::Size | WindowMessage::SetFocus | WindowMessage::Activate(true) => {
                self.full_screen.then(|| self.clip_cursor_to_window(*held)).flatten()
            }
            WindowMessage::Activate(false) => {
                // ReleaseCursor gives back the clip kept for the hold, or none, and shows the cursor; UnclipCursor, the
                // hold gone, then lets go of the platform's own clip.
                let released = self.release_cursor(held);
                self.unclip_cursor(false).or(released)
            }
            WindowMessage::KillFocus => self.unclip_cursor(*held),
        }
    }
}

/// The window messages whose handling in `OnWindowMessage` (0x00414970) touches the cursor's clip
/// ([`Platform::on_window_message`]). The rest of the window procedure:
///
/// - WM_MOUSEMOVE (0x200) and WM_MOUSELEAVE (0x2A3), the cursor point kept on the raw input device:
///   the app's `input::bindings::held_cursor_point`.
/// - WM_ACTIVATEAPP (0x1C)'s active byte (+0x61, 0x00414B4E, 0x00414B65): the app's `audio::audio_device::AppActive`.
/// - Bevy's and winit's, which own the window procedure here: WM_KEYDOWN and WM_KEYUP queued as key events
///   (`QueueKeyEvent` 0x00414860; Bevy's key messages, input/bindings.rs), WM_CHAR's characters other than 0 added to
///   the typed ones (0x00414D9F-0x00414DB3; Bevy's key text, `paragon_gui::keys::typed_characters`), the mouse captured
///   from the left button's press to its release (0x00414F82, 0x00414FB1), the cursor known to be in the client area
///   (+0x9C and the device's +0x178, set at WM_NCHITTEST's first client hit 0x00414A81-0x00414AC0 with the leave
///   tracked, cleared at WM_MOUSELEAVE: the window's cursor being there), the device's +0x29 set on activation
///   (0x00414A43), for which `PollKeyboard` (0x0087FCF0) drops that poll's keys and releases the held ones (Bevy
///   releases them as the focus goes), WM_DESTROY's `PostQuitMessage(0)` (0x004149F5; Bevy's exit when the window is
///   closed), and `DefWindowProcW` for the rest.
/// - Alt+Enter (WM_SYSKEYUP 0x105 with VK_RETURN, 0x00414E76-0x00414EE4): `VideoOptions.FullScreen` (+0x410) turned
///   over and `CommitOptionsMessage` sent to the client options: `panels::options::Options::toggle_full_screen` and
///   `commit_options_message`, from the app's ui/options_menu.rs. The handler writes no +0x5F
///   ([`Platform::full_screen`]) itself; the display mode change the commit asks for does, as every one does:
///   `SetPendingDisplayMode` (0x00413D70) stores `!windowed` there and `ApplyPendingDisplayMode` (0x00413CB0) clips the
///   cursor to the window or lets it go by it. The app's ui/options_menu.rs does both where it takes the options'
///   display change, so the byte follows the mode live; `CreateMainWindow`'s copy (0x00416854) is its start value.
///
/// Left, each for its reason:
///
/// - The developer console (WM_CHAR 0x00414C90-0x00414D95: the character at 0x00AF02C0 pushes the "Console" input
///   mode and sets the game's +0x1EE, every character goes to the console's slot +0xC, Enter or a newline pops the
///   mode, and an open console keeps the characters from the typed ones; WM_KEYDOWN 0x00414C19-0x00414C3D: the up
///   and down arrows to its slot +0x18). All of WM_CHAR's part is behind the game's +0x270 byte, which only the
///   command line's option at 0x00ADEB3C sets (`ProcessCommandLineOption` 0x00404B10, 0x00404F56); Paragon takes no
///   such option and has no console object (`crate::interface::console` runs its commands only), so the
///   console is never open and every character other than 0 is a typed one.
/// - The print-screen key's hot key (`RegisterHotKey` on activation, 0x00414B48, dropped on deactivation, 0x00414B5F;
///   WM_HOTKEY 0x312 the press of key 0xB7, 0x00415019-0x004150B6, and WM_KEYUP with VK_SNAPSHOT its release,
///   0x00414DD4-0x00414E4E, both through `SetPendingEvent` 0x00413840): a system hot key is a native call Paragon
///   does not make; the key's press and release are Bevy's, as every key's.
/// - WM_SYSCOMMAND's SC_KEYMENU (0xF100) swallowed (0x00414F6B) and WM_ERASEBKGND (0x14) swallowed while the game's
///   +0x1F0 is set (0x00414B9A): winit's window procedure, which Paragon cannot reach without native code.
/// - WM_NCHITTEST's first client hit also sets the window class's cursor (`SetCursor` of +0x90, 0x00414A9E) and asks
///   for the "standard" one (slot +0x3C, `SetCursorByName` 0x00415490, 0x00414AE3): input/cursor.rs asks for the
///   frame's cursor every frame, which the exe's modes do too, so the one set here lasts no longer than the frame.
/// - WM_COPYDATA (0x4A) of type 1, the content installer's completion handed to
///   `OnlineFeatures::HandleContentInstallerComplete` (0x004790D0): Paragon has no content installer to send it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMessage {
    /// WM_MOVE (3).
    Move,
    /// WM_SIZE (5).
    Size,
    /// WM_ACTIVATE (6): active (wParam not 0) or not.
    Activate(bool),
    /// WM_SETFOCUS (7).
    SetFocus,
    /// WM_KILLFOCUS (8).
    KillFocus,
}

/// The edge of the client area's left and top, under which `GetCursorEdge` reads -1 (`CMP [ESP+4], 0x0; JG` at
/// 0x004139ED and 0x00413A1F: a coordinate under 1).
const CURSOR_EDGE_NEAR: i32 = 1;

/// What `GetCursorEdge` takes off the back buffer's width and height for the right and bottom edge (`SUB EAX, 0x1` at
/// 0x00413A13 and 0x00413A43).
const CURSOR_EDGE_FAR: i32 = 1;

/// `Eclipse::PlatformWin32::GetCursorEdge` (0x004139C0): which edge of the window the cursor is at, from its client
/// point (`GetCursorPos` then `ScreenToClient` on the window +0x48; `None`, the exe's false, where either fails). Each
/// axis is -1 under 1, 1 from the back buffer's width (graphics slot 0x40) or height (slot 0x3C) less 1, else 0: [x,
/// y], y down.
pub fn get_cursor_edge(client: Option<[i32; 2]>, back_buffer: [i32; 2]) -> Option<[i32; 2]> {
    let edge = |v: i32, size: i32| {
        if v < CURSOR_EDGE_NEAR {
            -1
        } else {
            i32::from(v >= size - CURSOR_EDGE_FAR)
        }
    };
    client.map(|[x, y]| [edge(x, back_buffer[0]), edge(y, back_buffer[1])])
}
