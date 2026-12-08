//! Main window placement (`MakeWindow`), device window mode sizing (`device_window`), and exclusive full-screen focus
//! loss/recovery (`ExclusiveDevice`).

use crate::gui::panels::options::{DisplayMode, ListedMode, full_screen_mode};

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

/// How a windowed device's back buffer takes its size from the request: `FitCreationParametersToMode` (0x00866E00)'s
/// size option (the sixth of its match options), kept as asked (1) or the adapter's mode nearest it (2,
/// `FindClosestDisplayResolution` 0x00866250). A full-screen device's is always the nearest mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowedSize {
    /// The start's: `D3DGraphicsDriverManager::AcquireGraphicsDriver` (0x00865860) asks 1 for a windowed device and 2
    /// for a full-screen one (`windowed ? 1 : 2`).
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

/// The window the device asks for `mode`, from the default adapter's display (adapter 0, the one every request names
/// and `ScoreModeAgainstRequest` 0x00866410 prefers: the primary display), its `listed` modes and the rate it runs at
/// now:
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
/// (+0x410) is 0, with [`WindowedSize::Kept`]; an OK's or Alt+Enter's `SetDisplayMode` asks with
/// [`WindowedSize::Nearest`].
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
/// lets the cursor go on WM_ACTIVATE (inactive) and WM_KILLFOCUS ([`super::Platform::on_window_message`]) and marks the
/// app inactive on WM_ACTIVATEAPP. The rest is the Direct3D 9 runtime's, for a device made without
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
