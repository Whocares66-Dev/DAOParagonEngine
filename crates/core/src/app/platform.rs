//! The platform's cursor clip (`Eclipse::PlatformWin32`): the window's cursor confined to the client area or let go, across
//! the window's messages, and which edge of the window the cursor is at; where the main window is placed, and the window
//! its device asks for (windowed, or exclusive full screen at a mode of the display), and an exclusive device lost to the
//! app's deactivation and reset at its reactivation. The host gives it the window's events
//! and the display's modes and applies its answers.

use crate::gui::panels::options::{DisplayMode, ListedMode, full_screen_mode};

/// What the platform does to the window's cursor clip: `ClipCursor` of the client area (winit's Confined) or
/// `ClipCursor(NULL)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorClip {
    Confined,
    None,
}

/// The platform's cursor clip state (`Eclipse::PlatformWin32`): `full_screen`, the +0x5F byte that `CreateMainWindow`
/// (0x00416760, 0x00416854) copies from the client options' +0x410, `VideoOptions.FullScreen` (its name given at
/// `CClientOptions::CClientOptions` 0x005E7DD0); `clipped`, the +0x5D byte that `ClipCursorToWindow` (0x00413900) sets and
/// `UnclipCursor` (0x004139A0) clears. The cursor held by the orbit (the platform's +0x5E, set by slot 13 0x00414630) is
/// the camera's `cursor_held`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub full_screen: bool,
    pub clipped: bool,
}

impl Platform {
    /// `Eclipse::PlatformWin32::ClipCursorToWindow` (0x00413900, the platform's vtable +0x2C): the cursor clipped to the
    /// window's client area (the window's rect less half the width's border on each side and below, and the client's height
    /// above that, 0x00413927-0x00413959: winit's Confined), unless the cursor is held, when the clip is kept for the
    /// hold's release in place of being applied (+0x5E, 0x0041395B: +0x34 to +0x40 written). The clip is marked set
    /// either way (+0x5D). The grab mode to apply, if any.
    pub fn clip_cursor_to_window(&mut self, held: bool) -> Option<CursorClip> {
        self.clipped = true;
        (!held).then_some(CursorClip::Confined)
    }

    /// `Eclipse::PlatformWin32::UnclipCursor` (0x004139A0, the platform's vtable +0x30): a clip of the platform's own (+0x5D)
    /// is let go (`ClipCursor(NULL)`) unless the cursor is held (+0x5E), and marked gone either way; with none, nothing. The
    /// grab mode to apply, if any.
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
    /// Left to the window: the rect's place (0x00414640-0x004146A6, the device's client point moved to the screen by the
    /// window's rect, half its width's border and the client's height) is the cursor's own, which the window's lock
    /// keeps without the arithmetic; and the clip read into +0x34 (`GetClipCursor`, 0x00414663) is only read back by
    /// [`Self::release_cursor`] under the platform's own clip (+0x5D), where it is the client area.
    pub fn hold_cursor(&self, held: &mut bool) -> bool {
        !std::mem::replace(held, true)
    }

    /// `Eclipse::PlatformWin32::ReleaseCursor` (0x00414700, the platform's vtable +0x38): the orbit's hold (+0x5E) let go.
    /// With the platform's own clip set (+0x5D) the clip kept for the hold (+0x34: the client area, which `HoldCursor`
    /// 0x00414630 read with GetClipCursor or `ClipCursorToWindow` wrote while held) is given back, else none
    /// (0x00414709-0x00414717); the cursor is shown and the hold cleared (0x00414737-0x0041473F). Not held, nothing
    /// (0x00414703). The grab mode to apply, if any: the cursor is shown exactly when one is returned.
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

    /// The cursor's part of `PumpMessages` (0x004147B0): the window's clip made again each frame when the platform is full
    /// screen (+0x5F set: vtable +0x2C, [`Self::clip_cursor_to_window`]), let go when it is not (+0x30,
    /// [`Self::unclip_cursor`]), 0x004147CB-0x004147DD.
    pub fn pump_cursor(&mut self, held: bool) -> Option<CursorClip> {
        if self.full_screen {
            self.clip_cursor_to_window(held)
        } else {
            self.unclip_cursor(held)
        }
    }

    /// The cursor's part of `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970), the window procedure, for `message`.
    /// `held` is the orbit's hold (+0x5E), let go here when the window is deactivated. The grab mode to apply, if any.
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
///   `commit_options_message`, from the app's ui/options_menu.rs. The platform's +0x5F ([`Platform::full_screen`]) is
///   not written by it: `CreateMainWindow` copies the option once (0x00416854).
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

/// `Eclipse::PlatformWin32::GetCursorEdge` (0x004139C0): which edge of the window the cursor is at, from its client point
/// (`GetCursorPos` then `ScreenToClient` on the window +0x48; `None`, the exe's false, where either fails). Each axis is
/// -1 under 1, 1 from the back buffer's width (graphics slot 0x40) or height (slot 0x3C) less 1, else 0: [x, y], y down.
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

/// `Eclipse::PlatformWin32::MakeWindow` (0x00413B10)'s place for the main window, the top left corner `CreateWindowExW`
/// is given (0x00413BB5): the whole window (`window`, the client size made a window rectangle by `AdjustWindowRectEx`
/// with the style 0x80CA0000, 0x00413B55: its frame and title bar included) centred on the desktop (`desktop`, the
/// size of `GetClientRect(GetDesktopWindow())`, 0x00413B19-0x00413B25). Each axis is half the desktop's size less the
/// window's, halved signed toward zero (`CDQ; SUB EAX, EDX; SAR EAX, 1` at 0x00413B77-0x00413B8E and
/// 0x00413B90-0x00413B9E), so a window larger than the desktop is placed past its left and top edges: at a resolution
/// of the desktop's size the frame hangs off both sides and the client area spans the desktop's width.
pub fn make_window_position(desktop: [i32; 2], window: [i32; 2]) -> [i32; 2] {
    [(desktop[0] - window[0]) / 2, (desktop[1] - window[1]) / 2]
}

/// The least width and height of a windowed back buffer: `D3DGraphicsDriverManager::ResetDevice` (0x00865B40) raises a
/// smaller one to 200 (0x00865BBA, 0x00865BC2) and sizes the window's client area to the result (`SetWindowPos`).
pub const LEAST_WINDOWED_SIDE: u32 = 200;

/// How a windowed device's back buffer takes its size from the request: `FitCreationParametersToMode` (0x00866E00)'s size
/// option (the sixth of its match options), kept as asked (1) or the adapter's mode nearest it (2,
/// `FindClosestDisplayResolution` 0x00866250). A full-screen device's is always the nearest mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowedSize {
    /// The start's: `D3DGraphicsDriverManager::AcquireGraphicsDriver` (0x00865860) asks 1 for a windowed device and 2 for
    /// a full-screen one (`windowed ? 1 : 2`).
    Kept,
    /// `D3DGraphicsDriver::SetDisplayMode` (0x0086ADF0)'s, after an OK or Alt+Enter: 2 either way.
    Nearest,
}

/// The window a device is made or changed for ([`device_window`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceWindow {
    /// Windowed, the client area the back buffer's size.
    Windowed { width: u32, height: u32 },
    /// An exclusive full-screen swap chain (`pp.Windowed` 0) at a mode the default adapter's display lists, which the
    /// display is switched to.
    FullScreen(ListedMode),
}

/// The window the device asks for `mode`, from the default adapter's display (adapter 0, the one every request names and
/// `ScoreModeAgainstRequest` 0x00866410 prefers: the primary display), its `listed` modes and the rate it runs at now:
///
/// - Full screen: an exclusive device at the mode [`full_screen_mode`] picks (the size nearest the asked, the refresh
///   nearest the desktop's: `FitCreationParametersToMode` 0x00866E00), or None where the display lists none of the
///   format, for which the exe's device cannot be made (`CreateDevice` given a mode the adapter has not) and the window
///   is left as it is.
/// - Windowed: the asked size, or the adapter's mode nearest it where `windowed_size` says so (none listed, the asked
///   size, as `FindClosestDisplayResolution` hands it back), each side at least [`LEAST_WINDOWED_SIDE`].
///
/// The start (`EclipseGame::InitializeGraphics` 0x0040E4F0 -> `IGraphicsInternal::StartRenderer` 0x00529C70) asks the
/// options' ResolutionWidth and ResolutionHeight (the command line's size in their place), windowed where FullScreen
/// (+0x410) is 0, with [`WindowedSize::Kept`]; an OK's or Alt+Enter's `SetDisplayMode` asks with [`WindowedSize::Nearest`].
pub fn device_window(
    mode: DisplayMode,
    windowed_size: WindowedSize,
    listed: &[ListedMode],
    desktop_refresh: Option<u32>,
) -> Option<DeviceWindow> {
    let want = (mode.width, mode.height);
    if !mode.windowed {
        return full_screen_mode(listed, want, desktop_refresh).map(DeviceWindow::FullScreen);
    }
    let (width, height) = match windowed_size {
        WindowedSize::Kept => want,
        WindowedSize::Nearest => full_screen_mode(listed, want, None).map_or(want, |m| (m.width, m.height)),
    };
    Some(DeviceWindow::Windowed {
        width: width.max(LEAST_WINDOWED_SIDE),
        height: height.max(LEAST_WINDOWED_SIDE),
    })
}

/// What becomes of an exclusive device's window as the app loses and regains the focus
/// ([`ExclusiveDevice::on_activate_app`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExclusiveFocus {
    /// The device lost: the display given back the desktop's mode and the window minimised.
    Leave,
    /// The device reset at the mode it was lost at: the display switched back to it and the window shown over it.
    Restore(ListedMode),
}

/// An exclusive full-screen device across the app's deactivation and reactivation: the mode of a device lost to the
/// deactivation, kept for its reset.
///
/// The game's own code does nothing to the display or the window on a focus change: `OnWindowMessage` (0x00414970) only
/// lets the cursor go on WM_ACTIVATE (inactive) and WM_KILLFOCUS ([`Platform::on_window_message`]) and marks the app
/// inactive on WM_ACTIVATEAPP. The rest is the Direct3D 9 runtime's, for a device made without
/// `D3DCREATE_NOWINDOWCHANGES` (`AcquireGraphicsDriver` 0x00865860 asks `ChooseBehaviorFlags` 0x00865610's vertex
/// processing and `D3DCREATE_MULTITHREADED`, nothing more): an exclusive device's focus window deactivated is minimised
/// and the desktop's display mode restored, and the device is lost. The game sees the loss as `Present` (0x00868400)
/// failing with `D3DERR_DEVICELOST`, which `GraphicsDriver::PresentSurface` (0x0053A7B0) keeps as the graphics' +0xCB
/// cleared; the next frame's `IGraphicsInternal::HandleDeviceEvents` (0x0052A210) then recovers it
/// (`Renderer::RecoverDevice` 0x00459400 -> `D3DGraphicsDriver::ResetDevice` 0x0086B030): `TestCooperativeLevel` polled
/// every 100 ms until the device can be reset, which is once the app is active again, then `Reset` with the creation
/// parameters kept (`parameterCopy`: the same exclusive mode, the display switched back to it) and `ApplyWindowStyle`
/// (0x00869BD0: the full-screen style, the window shown). A windowed device is not lost to a focus change.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ExclusiveDevice {
    /// The mode of the exclusive device lost to the app's deactivation, None while none is lost.
    pub lost: Option<ListedMode>,
}

impl ExclusiveDevice {
    /// The app deactivated (`active` false) or activated, the device exclusive at `exclusive` or windowed (None):
    ///
    /// - Deactivated with an exclusive device: it is lost at its mode, [`ExclusiveFocus::Leave`].
    /// - Activated with a device lost: it is reset at the mode it was lost at, [`ExclusiveFocus::Restore`].
    /// - Else nothing: a windowed device keeps its window, and an activation with no device lost has nothing to reset.
    pub fn on_activate_app(&mut self, active: bool, exclusive: Option<ListedMode>) -> Option<ExclusiveFocus> {
        if active {
            return self.lost.take().map(ExclusiveFocus::Restore);
        }
        let mode = exclusive?;
        self.lost = Some(mode);
        Some(ExclusiveFocus::Leave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MakeWindow (0x00413B10) shall place the main window with its whole rectangle, frame and title bar included,
    /// centred on the desktop: each corner coordinate is half the desktop's size less the window's.
    #[test]
    fn the_main_window_is_centred_by_its_whole_rectangle() {
        // A 1280 x 720 client with a 3-pixel frame and a 23-pixel title bar: a 1286 x 749 window.
        assert_eq!(make_window_position([1920, 1080], [1286, 749]), [317, 165]);
    }

    /// MakeWindow (0x00413B10) shall place a window larger than the desktop past the desktop's left and top edges, the
    /// excess halved toward zero, never stopped at the desktop's corner: a client of the desktop's width then has its
    /// first column on the desktop's first and its last on the desktop's last (#496).
    #[test]
    fn a_window_larger_than_the_desktop_hangs_off_its_left_and_top() {
        // A 1920 x 1200 client on a 1920 x 1200 desktop, framed 3 pixels a side under a 23-pixel title bar.
        let (frame, width) = (3, 1920);
        let [x, y] = make_window_position([width, 1200], [width + 2 * frame, 1229]);
        assert_eq!([x, y], [-3, -14]);
        assert_eq!(x + frame, 0);
        assert_eq!(x + frame + width - 1, width - 1);
        // An odd excess halves toward zero, not toward minus infinity.
        assert_eq!(make_window_position([1920, 1080], [1921, 1081]), [0, 0]);
    }

    fn mode(width: u32, height: u32, windowed: bool) -> DisplayMode {
        DisplayMode {
            width,
            height,
            windowed,
        }
    }

    fn listed(width: u32, height: u32, hz: u32) -> ListedMode {
        ListedMode {
            width,
            height,
            bits: 32,
            refresh_millihertz: hz * 1000,
        }
    }

    /// A display's modes: 1920 x 1080 at 60 and 144 Hz, 1280 x 720 and 1024 x 768 at 60 Hz.
    fn display() -> [ListedMode; 4] {
        [
            listed(1920, 1080, 60),
            listed(1920, 1080, 144),
            listed(1280, 720, 60),
            listed(1024, 768, 60),
        ]
    }

    /// With FullScreen set, the start (StartRenderer 0x00529C70 -> AcquireGraphicsDriver 0x00865860) shall make the device
    /// an exclusive full-screen one at the display's mode nearest the asked size, at the refresh nearest the desktop's,
    /// never a window (#575).
    #[test]
    fn a_full_screen_start_asks_exclusive_full_screen_at_the_nearest_mode() {
        let modes = display();
        assert_eq!(
            device_window(mode(1920, 1080, false), WindowedSize::Kept, &modes, Some(144_000)),
            Some(DeviceWindow::FullScreen(modes[1]))
        );
        assert_eq!(
            device_window(mode(1300, 740, false), WindowedSize::Kept, &modes, Some(60_000)),
            Some(DeviceWindow::FullScreen(modes[2])),
            "an unlisted size: the nearest listed"
        );
    }

    /// A full-screen device shall not be asked where the display lists no mode of the format: the window is left as it is.
    #[test]
    fn a_full_screen_device_with_no_mode_listed_asks_nothing() {
        assert_eq!(
            device_window(mode(1920, 1080, false), WindowedSize::Kept, &[], Some(60_000)),
            None
        );
    }

    /// AcquireGraphicsDriver 0x00865860 shall keep a windowed start's size as asked (its size option 1), not the display's
    /// nearest mode.
    #[test]
    fn a_windowed_start_keeps_the_asked_size() {
        assert_eq!(
            device_window(mode(1000, 700, true), WindowedSize::Kept, &display(), Some(60_000)),
            Some(DeviceWindow::Windowed {
                width: 1000,
                height: 700
            })
        );
    }

    /// SetDisplayMode 0x0086ADF0 shall give a windowed device the display's mode nearest the asked size (its size option
    /// 2), and the asked size where the display lists none.
    #[test]
    fn set_display_mode_gives_a_window_the_nearest_listed_size() {
        assert_eq!(
            device_window(mode(1000, 700, true), WindowedSize::Nearest, &display(), Some(60_000)),
            Some(DeviceWindow::Windowed {
                width: 1024,
                height: 768
            })
        );
        assert_eq!(
            device_window(mode(1000, 700, true), WindowedSize::Nearest, &[], None),
            Some(DeviceWindow::Windowed {
                width: 1000,
                height: 700
            })
        );
    }

    /// ResetDevice 0x00865B40 shall raise a windowed back buffer's width or height under 200 to 200.
    #[test]
    fn a_windowed_back_buffer_is_at_least_200_a_side() {
        assert_eq!(
            device_window(mode(100, 150, true), WindowedSize::Kept, &[], None),
            Some(DeviceWindow::Windowed {
                width: LEAST_WINDOWED_SIDE,
                height: LEAST_WINDOWED_SIDE
            })
        );
        assert_eq!(
            device_window(mode(100, 900, true), WindowedSize::Kept, &[], None),
            Some(DeviceWindow::Windowed {
                width: LEAST_WINDOWED_SIDE,
                height: 900
            })
        );
    }

    /// When the app is deactivated with an exclusive full-screen device, the device shall be lost: the display given back
    /// the desktop's mode and the window minimised (the Direct3D 9 runtime for a device without D3DCREATE_NOWINDOWCHANGES,
    /// ChooseBehaviorFlags 0x00865610), its mode kept (#576).
    #[test]
    fn deactivation_loses_an_exclusive_device_at_its_mode() {
        let mut device = ExclusiveDevice::default();
        assert_eq!(
            device.on_activate_app(false, Some(display()[1])),
            Some(ExclusiveFocus::Leave)
        );
        assert_eq!(device.lost, Some(display()[1]));
    }

    /// When the app is activated with its exclusive device lost, the device shall be reset at the mode it was lost at
    /// (ResetDevice 0x0086B030: Reset with the creation parameters kept), the display switched back to it, and no
    /// longer be lost (#576).
    #[test]
    fn activation_resets_a_lost_device_at_the_mode_it_was_lost_at() {
        let mut device = ExclusiveDevice::default();
        device.on_activate_app(false, Some(display()[2]));
        assert_eq!(
            device.on_activate_app(true, None),
            Some(ExclusiveFocus::Restore(display()[2])),
            "the window is windowed while lost: the mode is the one kept"
        );
        assert_eq!(device.lost, None);
        assert_eq!(device.on_activate_app(true, Some(display()[2])), None, "reset once");
    }

    /// A windowed device shall keep its window and the display its mode across a deactivation and an activation.
    #[test]
    fn a_windowed_device_is_not_lost_to_a_focus_change() {
        let mut device = ExclusiveDevice::default();
        assert_eq!(device.on_activate_app(false, None), None);
        assert_eq!(device.on_activate_app(true, None), None);
        assert_eq!(device, ExclusiveDevice::default());
    }

    /// While the exclusive device is lost, a further deactivation shall keep the mode it was lost at.
    #[test]
    fn a_deactivation_while_lost_keeps_the_lost_mode() {
        let mut device = ExclusiveDevice::default();
        device.on_activate_app(false, Some(display()[1]));
        assert_eq!(device.on_activate_app(false, None), None);
        assert_eq!(
            device.on_activate_app(true, None),
            Some(ExclusiveFocus::Restore(display()[1]))
        );
    }

    /// A reactivation followed by a deactivation (both within one frame's messages, or apart) shall lose the device again
    /// at the mode it was reset at.
    #[test]
    fn a_reactivation_then_a_deactivation_lose_the_device_again() {
        let mut device = ExclusiveDevice::default();
        device.on_activate_app(false, Some(display()[0]));
        let Some(ExclusiveFocus::Restore(mode)) = device.on_activate_app(true, None) else {
            panic!("a lost device is reset on activation");
        };
        assert_eq!(device.on_activate_app(false, Some(mode)), Some(ExclusiveFocus::Leave));
        assert_eq!(device.lost, Some(display()[0]));
    }

    /// GetCursorEdge (0x004139C0): no client point (GetCursorPos or ScreenToClient failed) is false, no edge.
    #[test]
    fn no_cursor_point_reads_no_edge() {
        assert_eq!(get_cursor_edge(None, [1920, 1080]), None);
    }

    /// GetCursorEdge: x under 1 (0 or off the left) is -1.
    #[test]
    fn cursor_x_under_one_is_the_left_edge() {
        assert_eq!(get_cursor_edge(Some([0, 500]), [1920, 1080]), Some([-1, 0]));
        assert_eq!(get_cursor_edge(Some([-40, 500]), [1920, 1080]), Some([-1, 0]));
        assert_eq!(get_cursor_edge(Some([1, 500]), [1920, 1080]), Some([0, 0]));
    }

    /// GetCursorEdge: x from the back buffer's width less 1 (slot 0x40), on or past it, is 1; under it 0.
    #[test]
    fn cursor_x_from_width_less_one_is_the_right_edge() {
        assert_eq!(get_cursor_edge(Some([1919, 500]), [1920, 1080]), Some([1, 0]));
        assert_eq!(get_cursor_edge(Some([2500, 500]), [1920, 1080]), Some([1, 0]));
        assert_eq!(get_cursor_edge(Some([1918, 500]), [1920, 1080]), Some([0, 0]));
    }

    /// GetCursorEdge: y under 1 is -1 (the top: y counts down).
    #[test]
    fn cursor_y_under_one_is_the_top_edge() {
        assert_eq!(get_cursor_edge(Some([900, 0]), [1920, 1080]), Some([0, -1]));
        assert_eq!(get_cursor_edge(Some([900, -3]), [1920, 1080]), Some([0, -1]));
        assert_eq!(get_cursor_edge(Some([900, 1]), [1920, 1080]), Some([0, 0]));
    }

    /// GetCursorEdge: y from the back buffer's height less 1 (slot 0x3C) is 1 (the bottom); under it 0.
    #[test]
    fn cursor_y_from_height_less_one_is_the_bottom_edge() {
        assert_eq!(get_cursor_edge(Some([900, 1079]), [1920, 1080]), Some([0, 1]));
        assert_eq!(get_cursor_edge(Some([900, 1300]), [1920, 1080]), Some([0, 1]));
        assert_eq!(get_cursor_edge(Some([900, 1078]), [1920, 1080]), Some([0, 0]));
    }

    /// GetCursorEdge: each axis on its own, x against the width and y against the height (a corner is both; a point
    /// past the height but inside the width is not a right edge).
    #[test]
    fn cursor_axes_are_judged_apart() {
        assert_eq!(get_cursor_edge(Some([0, 0]), [800, 600]), Some([-1, -1]));
        assert_eq!(get_cursor_edge(Some([799, 599]), [800, 600]), Some([1, 1]));
        assert_eq!(get_cursor_edge(Some([0, 599]), [800, 600]), Some([-1, 1]));
        assert_eq!(get_cursor_edge(Some([700, 300]), [800, 600]), Some([0, 0]));
        assert_eq!(get_cursor_edge(Some([300, 700]), [800, 600]), Some([0, 1]));
    }

    fn platform(full_screen: bool, clipped: bool) -> Platform {
        Platform { full_screen, clipped }
    }

    /// Full screen (+0x5F set): `PumpMessages` (0x004147D5) calls vtable +0x2C, `ClipCursorToWindow` 0x00413900, which
    /// clips the cursor to the window's client area (0x0041398E) and marks the clip (+0x5D, 0x00413995).
    #[test]
    fn full_screen_confines_the_cursor_to_the_window_each_frame() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(false), Some(CursorClip::Confined));
        assert!(p.clipped);
        // Every frame again, not only the first.
        assert_eq!(p.pump_cursor(false), Some(CursorClip::Confined));
        assert!(p.clipped);
    }

    /// With the cursor held (+0x5E), `ClipCursorToWindow` keeps the rect for the hold's release (0x00413971) and applies
    /// no clip, but still marks it (+0x5D, 0x0041397E).
    #[test]
    fn full_screen_with_the_cursor_held_applies_no_clip_but_marks_it() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(true), None);
        assert!(p.clipped);
    }

    /// Not full screen: vtable +0x30, `UnclipCursor` 0x004139A0, lets go of the platform's own clip (`ClipCursor(NULL)`)
    /// and clears the mark.
    #[test]
    fn windowed_lets_go_of_the_platforms_clip() {
        let mut p = platform(false, true);
        assert_eq!(p.pump_cursor(false), Some(CursorClip::None));
        assert!(!p.clipped);
    }

    /// Not full screen, the cursor held: `UnclipCursor` releases nothing (the `CMP [+0x5E]` skips `ClipCursor`), so the
    /// orbit's lock stays, but the mark is cleared.
    #[test]
    fn windowed_with_the_cursor_held_keeps_the_hold_and_clears_the_mark() {
        let mut p = platform(false, true);
        assert_eq!(p.pump_cursor(true), None);
        assert!(!p.clipped);
    }

    /// Not full screen and nothing clipped by the platform: `UnclipCursor` does nothing, so a frame does not touch the
    /// cursor's grab (a grab made elsewhere is not released).
    #[test]
    fn windowed_with_nothing_clipped_leaves_the_cursor_alone() {
        let mut p = platform(false, false);
        assert_eq!(p.pump_cursor(false), None);
        assert_eq!(p.pump_cursor(true), None);
        assert!(!p.clipped);
    }

    /// The hold and the clip together: a clip marked during a hold is applied on the first frame after the hold ends, and
    /// a windowed frame after a full-screen clip lets it go once only.
    #[test]
    fn a_clip_marked_while_held_is_applied_once_the_hold_ends() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(true), None);
        assert_eq!(p.pump_cursor(false), Some(CursorClip::Confined));
        p.full_screen = false;
        assert_eq!(p.pump_cursor(false), Some(CursorClip::None));
        assert_eq!(p.pump_cursor(false), None);
    }

    /// `HoldCursor` 0x00414630 with +0x5E already set jumps to the end (0x00414636-0x0041463A): no clip, no
    /// ShowCursor, nothing written; no hold is taken and the byte stays set.
    #[test]
    fn holding_a_held_cursor_takes_no_hold() {
        for (full_screen, clipped) in [(false, false), (false, true), (true, false), (true, true)] {
            let p = platform(full_screen, clipped);
            let mut held = true;
            assert!(!p.hold_cursor(&mut held));
            assert!(held);
            assert_eq!(p, platform(full_screen, clipped));
        }
    }

    /// Not held: the clip, the hidden cursor and +0x5E = 1 (0x004146C3-0x004146F4), whatever the platform's own clip
    /// (+0x5D) and full screen (+0x5F), which the function reads nowhere and leaves as they are.
    #[test]
    fn holding_marks_the_hold_whatever_the_platforms_clip() {
        for (full_screen, clipped) in [(false, false), (false, true), (true, false), (true, true)] {
            let p = platform(full_screen, clipped);
            let mut held = false;
            assert!(p.hold_cursor(&mut held));
            assert!(held);
            assert_eq!(p, platform(full_screen, clipped));
        }
    }

    /// The gate reads the byte the hold wrote: a second call takes nothing, and after `ReleaseCursor` (0x00414700)
    /// clears +0x5E the hold is taken again.
    #[test]
    fn a_hold_is_taken_once_until_its_release() {
        let p = platform(false, false);
        let mut held = false;
        assert!(p.hold_cursor(&mut held));
        assert!(!p.hold_cursor(&mut held));
        assert!(!p.hold_cursor(&mut held));
        assert_eq!(p.release_cursor(&mut held), Some(CursorClip::None));
        assert!(p.hold_cursor(&mut held));
        assert!(held);
    }

    /// `SetHeldCursorPoint` (0x0087DF00) given -1, -1 (0x004146C9-0x004146E7): the device's point, the client's before
    /// the hold, reads -1, -1 once it is taken, whatever the window's cursor (`held_cursor_point`, which reads the
    /// hold).
    #[test]
    fn holding_writes_the_devices_point_minus_one() {
        use crate::input::bindings::{NO_CURSOR_POINT, held_cursor_point};
        let mut held = false;
        assert_eq!(held_cursor_point(held, Some((640, 360))), (640, 360));
        platform(false, false).hold_cursor(&mut held);
        assert_eq!(held_cursor_point(held, Some((640, 360))), NO_CURSOR_POINT);
        assert_eq!(held_cursor_point(held, Some((3, 4))), NO_CURSOR_POINT);
        assert_eq!(NO_CURSOR_POINT, (-1, -1));
    }

    /// A clip the platform makes while the hold lasts (`ClipCursorToWindow` 0x00413900, +0x5E set at 0x0041395B) is not
    /// applied over the hold's 1 x 1 clip, only marked (+0x5D) for the release.
    #[test]
    fn the_platforms_clip_does_not_replace_the_holds() {
        let mut p = platform(true, false);
        let mut held = false;
        assert!(p.hold_cursor(&mut held));
        assert_eq!(p.pump_cursor(held), None);
        assert!(p.clipped);
        assert!(!p.hold_cursor(&mut held));
    }

    /// `ReleaseCursor` 0x00414700 with +0x5E clear jumps to the end (0x00414703-0x00414707): no clip, no ShowCursor,
    /// nothing written, whatever the platform's clip.
    #[test]
    fn releasing_a_cursor_not_held_does_nothing() {
        for clipped in [false, true] {
            let p = platform(true, clipped);
            let mut held = false;
            assert_eq!(p.release_cursor(&mut held), None);
            assert!(!held);
            assert_eq!(p, platform(true, clipped));
        }
    }

    /// Held, the platform's clip set (+0x5D): `ClipCursor(+0x34)`, the client area kept for the hold (0x0041470F).
    #[test]
    fn releasing_with_the_platforms_clip_gives_back_the_client_area() {
        for full_screen in [false, true] {
            let mut held = true;
            assert_eq!(
                platform(full_screen, true).release_cursor(&mut held),
                Some(CursorClip::Confined)
            );
        }
    }

    /// Held, no platform clip (+0x5D clear): `ClipCursor(NULL)` (0x00414715).
    #[test]
    fn releasing_without_the_platforms_clip_frees_the_cursor() {
        for full_screen in [false, true] {
            let mut held = true;
            assert_eq!(
                platform(full_screen, false).release_cursor(&mut held),
                Some(CursorClip::None)
            );
        }
    }

    /// Held: `ShowCursor(TRUE)` (0x00414737), which the rule asks for by returning a clip, whichever clip it is.
    #[test]
    fn releasing_a_held_cursor_shows_it() {
        for clipped in [false, true] {
            let mut held = true;
            assert!(platform(false, clipped).release_cursor(&mut held).is_some());
        }
    }

    /// Held: +0x5E cleared (0x0041473F); the platform's own clip mark (+0x5D) is not touched, and a second release does
    /// nothing.
    #[test]
    fn releasing_clears_the_hold() {
        let p = platform(true, true);
        let mut held = true;
        p.release_cursor(&mut held);
        assert!(!held);
        assert!(p.clipped);
        assert_eq!(p.release_cursor(&mut held), None);
    }

    /// Held: `SetHeldCursorPoint(+0x94)` (0x0041471D-0x00414732): the device's point is the client's again, no longer
    /// -1, -1 (`held_cursor_point`, which reads the hold).
    #[test]
    fn releasing_gives_the_device_the_client_point_again() {
        use crate::input::bindings::{NO_CURSOR_POINT, held_cursor_point};
        let mut held = true;
        assert_eq!(held_cursor_point(held, Some((640, 360))), NO_CURSOR_POINT);
        platform(false, false).release_cursor(&mut held);
        assert_eq!(held_cursor_point(held, Some((640, 360))), (640, 360));
    }

    /// A clip `ClipCursorToWindow` made while held (kept at +0x34, marked +0x5D) is the one the release gives back.
    #[test]
    fn a_clip_made_while_held_is_given_back_by_the_release() {
        let mut p = platform(true, false);
        assert_eq!(p.pump_cursor(true), None);
        let mut held = true;
        assert_eq!(p.release_cursor(&mut held), Some(CursorClip::Confined));
    }

    /// A clip `UnclipCursor` (0x004139A0) let go of while held (+0x5D cleared at 0x004139B7, no `ClipCursor`) is not
    /// given back: the release reads the mark, not the rect kept at +0x34, and frees the cursor (0x00414715).
    #[test]
    fn a_clip_let_go_while_held_is_not_given_back_by_the_release() {
        let mut p = platform(false, true);
        let mut held = true;
        assert_eq!(p.pump_cursor(held), None);
        assert_eq!(p.release_cursor(&mut held), Some(CursorClip::None));
        assert!(!held);
    }

    /// WM_MOVE, WM_SIZE and WM_SETFOCUS on a full-screen platform: vtable +0x2C (0x00414B70-0x00414B81), the cursor
    /// confined to the window and the clip marked; held, the clip marked but not applied.
    #[test]
    fn move_size_and_set_focus_clip_the_cursor_when_full_screen() {
        for message in [WindowMessage::Move, WindowMessage::Size, WindowMessage::SetFocus] {
            let mut p = platform(true, false);
            let mut held = false;
            assert_eq!(
                p.on_window_message(message, &mut held),
                Some(CursorClip::Confined),
                "{message:?}"
            );
            assert!(p.clipped, "{message:?}");
            let mut p = platform(true, false);
            let mut held = true;
            assert_eq!(p.on_window_message(message, &mut held), None, "{message:?}");
            assert!(p.clipped && held, "{message:?}");
        }
    }

    /// The same messages on a windowed platform: 0x00414B74 returns at once, nothing clipped or let go.
    #[test]
    fn move_size_and_set_focus_do_nothing_when_windowed() {
        for message in [WindowMessage::Move, WindowMessage::Size, WindowMessage::SetFocus] {
            for clipped in [false, true] {
                let mut p = platform(false, clipped);
                let mut held = false;
                assert_eq!(p.on_window_message(message, &mut held), None, "{message:?}");
                assert_eq!(p, platform(false, clipped), "{message:?}");
            }
        }
    }

    /// WM_ACTIVATE to active: full screen, vtable +0x2C (0x00414A5D); windowed, nothing (0x00414A54).
    #[test]
    fn activation_clips_the_cursor_only_when_full_screen() {
        let mut p = platform(true, false);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::Activate(true), &mut held),
            Some(CursorClip::Confined)
        );
        assert!(p.clipped);
        let mut p = platform(false, false);
        assert_eq!(p.on_window_message(WindowMessage::Activate(true), &mut held), None);
        assert!(!p.clipped);
        // Activation never ends a hold.
        let mut p = platform(true, false);
        let mut held = true;
        assert_eq!(p.on_window_message(WindowMessage::Activate(true), &mut held), None);
        assert!(held && p.clipped);
    }

    /// WM_ACTIVATE to inactive (`OnWindowMessage` 0x00414970): ReleaseCursor (+0x38, 0x00414A1D) ends the hold, then
    /// UnclipCursor (+0x30, 0x00414A26), the hold gone, lets go of the platform's clip: the cursor free and both marks
    /// cleared, the full-screen option untouched. Clipped and not held, the clip alone is let go.
    #[test]
    fn deactivation_ends_the_hold_then_lets_go_of_the_clip() {
        for (full_screen, clipped) in [(true, true), (false, true), (true, false), (false, false)] {
            let mut p = platform(full_screen, clipped);
            let mut held = true;
            assert_eq!(
                p.on_window_message(WindowMessage::Activate(false), &mut held),
                Some(CursorClip::None),
                "full screen {full_screen}, clipped {clipped}"
            );
            assert!(!held && !p.clipped, "full screen {full_screen}, clipped {clipped}");
            assert_eq!(p.full_screen, full_screen, "the option is not touched");
        }
        let mut p = platform(true, true);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::Activate(false), &mut held),
            Some(CursorClip::None)
        );
        assert!(!p.clipped);
    }

    /// WM_KILLFOCUS (`OnWindowMessage` 0x00414970): UnclipCursor (+0x30) alone (0x00414B8A): the clip mark cleared, the
    /// clip let go unless the cursor is held, the hold kept; with no clip, nothing.
    #[test]
    fn kill_focus_lets_go_of_the_clip_but_not_the_hold() {
        let mut p = platform(true, true);
        let mut held = false;
        assert_eq!(
            p.on_window_message(WindowMessage::KillFocus, &mut held),
            Some(CursorClip::None)
        );
        assert!(!p.clipped);
        let mut p = platform(true, true);
        let mut held = true;
        assert_eq!(p.on_window_message(WindowMessage::KillFocus, &mut held), None);
        assert!(held && !p.clipped);
        let mut p = platform(true, false);
        let mut held = false;
        assert_eq!(p.on_window_message(WindowMessage::KillFocus, &mut held), None);
    }

    /// WM_ACTIVATE to inactive with nothing held and nothing clipped: ReleaseCursor's +0x5E test (0x00414703) and
    /// UnclipCursor's +0x5D test both do nothing, so the grab is left as it is.
    #[test]
    fn deactivation_with_nothing_held_or_clipped_leaves_the_cursor_alone() {
        for full_screen in [false, true] {
            let mut p = platform(full_screen, false);
            let mut held = false;
            assert_eq!(p.on_window_message(WindowMessage::Activate(false), &mut held), None);
            assert_eq!(p, platform(full_screen, false));
        }
    }

    /// A deactivation does not stop the frame's clip: on full screen, the next `PumpMessages` (0x004147B0) clips again.
    #[test]
    fn the_next_full_screen_frame_clips_again_after_a_deactivation() {
        let mut p = platform(true, true);
        let mut held = true;
        p.on_window_message(WindowMessage::Activate(false), &mut held);
        p.on_window_message(WindowMessage::KillFocus, &mut held);
        assert!(!p.clipped);
        assert_eq!(p.pump_cursor(held), Some(CursorClip::Confined));
        assert!(p.clipped);
    }
}
