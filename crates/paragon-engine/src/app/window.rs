use super::full_screen::FullScreenStyle;
use crate::{camera, grab_mode};
use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use paragon_core::app::platform::WindowMessage;

pub(super) fn add_window_systems(
    app: &mut App,
    options: &paragon_core::gui::panels::options::Options,
    startup_size: UVec2,
    background: bool,
) {
    let mut platform = Platform::from_options(options);
    if background {
        // A launch for automation stays a window whatever FullScreen says: full screen covers the display, and on
        // Windows takes the focus (winit's `force_window_active`).
        platform.0.full_screen = false;
    }
    app.insert_resource(platform)
        .init_resource::<FullScreenStyle>()
        .init_resource::<camera::projection::DesktopDisplaySize>()
        .insert_resource(camera::projection::AspectCorrectionOption {
            disabled: options.number("VideoOptions.DisableAspectRatioCorrection") != 0.0,
        })
        .insert_resource(StartupWindowSize(startup_size))
        .insert_resource(crate::render::render_scale::RenderResolution::with_selected(
            startup_size,
        ))
        .add_systems(First, (pump_messages, on_activate_app))
        .add_systems(
            Update,
            (
                name_primary_monitor,
                position_primary_window.run_if(resource_exists::<PendingWindowCenter>),
                camera::projection::capture_desktop_display_size,
                start_device_window.run_if(resource_exists::<StartupWindowSize>),
            )
                .chain(),
        );
    #[cfg(target_os = "linux")]
    app.add_systems(
        Update,
        super::full_screen::keep_wayland_borderless.before(start_device_window),
    );
    #[cfg(windows)]
    app.add_systems(Update, apply_executable_window_icon);
}

/// The main window's title, the string at 0x00AE0758: `Eclipse::PlatformWin32::CreateMainWindow` sets it with
/// `SetWindowTextW` (0x004168AD) once the window is made. The class name at 0x00AE0034, "DragonAge", which
/// `MakeWindow` (0x00413B10) creates the window with, is not what the title bar is left showing.
const MAIN_WINDOW_TITLE: &str = "Dragon Age";

/// `Eclipse::PlatformWin32::CreateMainWindow` (0x00416760): the main window, its client area `size` (the client
/// options' ResolutionWidth +0x420 by ResolutionHeight +0x430, the width given first, 0x00416814-0x00416824;
/// `window_size`) and its title [`MAIN_WINDOW_TITLE`]. `vsync` is the game's PresentationInterval (`Options::vsync`):
/// Fifo waits for the refresh, as DEFAULT does; IMMEDIATE is Bevy's AutoNoVsync.
///
/// The window opens at the requested client size centered on the primary monitor, and remains resizable and
/// maximizable so the player can drag to any size or maximize to fit in addition to choosing resolutions from
/// Video Options. `FullScreen` takes it to full screen with the device ([`start_device_window`]).
///
/// Left to Bevy and winit, which make the window: the Win32 class registered once (+0x5C, 0x00416794-0x004167FC), the
/// handle and the size kept on the platform (+0x48, +0x50, +0x54), and the false returned when the class or the window
/// cannot be made (0x004167F5). The options' +0x410 byte copied to the platform's +0x5F (0x00416854) is
/// [`Platform::full_screen`]. The cursors the exe loads next (`LoadCursors` 0x004158C0, at 0x004168B5) are
/// input/cursor.rs's Startup system, which needs no window handle.
pub fn create_main_window(size: UVec2, vsync: bool) -> Window {
    Window {
        title: MAIN_WINDOW_TITLE.into(),
        resolution: size.into(),
        present_mode: if vsync {
            bevy::window::PresentMode::Fifo
        } else {
            bevy::window::PresentMode::AutoNoVsync
        },
        resizable: true,
        enabled_buttons: bevy::window::EnabledButtons {
            maximize: true,
            ..default()
        },
        resize_constraints: bevy::window::WindowResizeConstraints {
            min_width: 640.0,
            min_height: 480.0,
            ..default()
        },
        position: bevy::window::WindowPosition::Centered(bevy::window::MonitorSelection::Primary),
        // The game's framebuffer is always an opaque 3D/GUI composite; leftover shader alpha
        // (glow masks, punch-through decal alpha, cloud blend alpha) must never composite with
        // the OS desktop behind the window (e.g. macOS Metal dark outlines on Static1_Punch edges).
        composite_alpha_mode: bevy::window::CompositeAlphaMode::Opaque,
        ..default()
    }
}

/// The main window of a launch for automation ([`crate::settings::Startup::background`]): made without the system's
/// focus, so the application the person is using keeps it. `Window::focused` at creation is what Bevy and winit make
/// the window and the app with (Bevy 0.20, bevy#24702). On macOS the event loop starts with
/// `with_activate_ignoring_other_apps(false)` when no startup window is to be focused (bevy_winit's
/// `WinitPlugin::build`), `create_windows` asks no `focus_window` (winit's `activateIgnoringOtherApps(true)`), and the
/// window is ordered in for an app that is not the active one, behind the active app's key window. On Windows winit
/// shows the window with SW_SHOWNOACTIVATE (`with_active(false)`, its MARKER_ACTIVATE flag). The person's own click on
/// the window focuses it as it does any window; the remote control's input needs no focus (remote/input.rs).
///
/// And kept out of where the person picks an application: `Window::skip_taskbar`, on Windows the taskbar's button and
/// on macOS the app's place in the Dock and the application switcher (our Bevy fork's bevy_winit starts an app whose
/// startup windows all skip the taskbar with winit's `ActivationPolicy::Accessory`). Each instance was one more
/// "paragon" in the Dock beside the player's own game, and a click on the wrong one activated an agent's (the system
/// log of two such changes on 2026-12-16: a mouse press, `SETFRONT` on its release, the Dock's reopen event).
pub(super) fn background_window(window: Window) -> Window {
    Window {
        focused: false,
        skip_taskbar: true,
        ..window
    }
}

/// Configured startup resolution from `PARAGON_SIZE` or `DragonAge.ini`, kept until [`start_device_window`] applies
/// the initial display mode so DPI scaling applied when winit creates the window cannot alter the requested mode (#575).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
struct StartupWindowSize(UVec2);

/// Pending post-resize centering of the primary window via [`paragon_core::app::platform::make_window_position`].
///
/// Scheduled by [`apply_window_mode`] whenever a windowed resolution is applied (both at startup and from in-game
/// Video Options / Alt+Enter). Waits for `bevy_winit` to apply `request_inner_size` before reading `outer_size()`
/// so macOS/Windows `set_outer_position` uses the new frame dimensions rather than the previous ones.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingWindowCenter {
    wait_frames: u8,
}

/// Apply [`paragon_core::app::platform::make_window_position`] to the primary window once winit has applied the
/// requested windowed size: its outer size (the client and the frame and title bar winit gave it, as
/// `AdjustWindowRectEx` gives the exe's) centred on the primary monitor, the desktop window's client rectangle. Bevy's
/// `Centered` centres the client area alone and stops at the monitor's corner, so a window of the desktop's size had
/// its frame on the screen's left edge and its last columns off the right, where the screen's edge pan (`ReadInput`
/// 0x007EE515) could not reach them (#496).
fn position_primary_window(
    mut commands: Commands,
    mut pending: ResMut<PendingWindowCenter>,
    mut primary: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    if pending.wait_frames > 0 {
        pending.wait_frames -= 1;
        return;
    }
    let Ok((entity, mut window)) = primary.single_mut() else {
        return;
    };
    if window.mode != bevy::window::WindowMode::Windowed {
        commands.remove_resource::<PendingWindowCenter>();
        return;
    }
    let sizes = bevy::winit::WINIT_WINDOWS.with_borrow(|winit| {
        let made = winit.get_window(entity)?;
        let desktop = made.primary_monitor()?.size().cast::<i32>();
        let outer = made.outer_size().cast::<i32>();
        Some(([desktop.width, desktop.height], [outer.width, outer.height]))
    });
    let Some((desktop, outer)) = sizes else {
        return;
    };
    let origin = paragon_core::app::platform::make_window_position(desktop, outer);
    window.position = bevy::window::WindowPosition::At(IVec2::from_array(origin));
    commands.remove_resource::<PendingWindowCenter>();
}

/// Applies Win32 executable icon resource ID 1 (embedded by `crates/paragon/build.rs`) to the primary window's
/// titlebar, Alt-Tab, and taskbar icons without duplicating icon bytes inside the binary.
///
/// Must run on the main thread (`NonSendMarker`): calling `SendMessageW` to a window owned by the main thread
/// from a Bevy worker thread deadlocks because the main thread waits on `Update` instead of pumping Win32 messages.
#[cfg(windows)]
fn apply_executable_window_icon(
    mut applied: Local<bool>,
    primary: Query<&bevy::window::RawHandleWrapper, With<PrimaryWindow>>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON,
        SM_CYSMICON, SendMessageW, WM_SETICON,
    };
    use windows::core::PCWSTR;

    if *applied {
        return;
    }
    let Ok(wrapper) = primary.single() else {
        return;
    };
    *applied = true;
    let wgpu::rwh::RawWindowHandle::Win32(handle) = wrapper.get_window_handle() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut core::ffi::c_void);
    let icon_id = PCWSTR(core::ptr::without_provenance(1));
    // SAFETY: `GetModuleHandleW(None)` returns the current process module handle; `LoadImageW` with `LR_SHARED`
    // loads system-owned shared icons from resource ID 1 if embedded (returning `Err` cleanly otherwise);
    // `SendMessageW(hwnd, WM_SETICON, ...)` assigns them to our live top-level Win32 window.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let hinst = Some(HINSTANCE(module.0));
        for (slot, cx_metric, cy_metric) in [(ICON_BIG, SM_CXICON, SM_CYICON), (ICON_SMALL, SM_CXSMICON, SM_CYSMICON)] {
            let cx = GetSystemMetrics(cx_metric);
            let cy = GetSystemMetrics(cy_metric);
            if let Ok(icon) = LoadImageW(hinst, icon_id, IMAGE_ICON, cx, cy, LR_SHARED) {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(slot as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
            }
        }
    }
}

/// The device `EclipseGame::InitializeGraphics` (0x0040E4F0) makes once the window is:
/// `IGraphicsInternal::StartRenderer` (0x00529C70) asks `AcquireGraphicsDriver` (0x00865860) for one at the configured
/// startup size (the options' resolution, or the command line's at +0x210 and +0x214 in its place, 0x0040E5B7 to
/// 0x0040E5CF: [`StartupWindowSize`] from [`window_size`], never the DPI-scaled size winit realized for the window),
/// windowed unless FullScreen (+0x410, the option [`paragon_core::app::platform::Platform::full_screen`] holds), on the
/// default adapter, the primary display. Core's `device_window` with the start's `WindowedSize::Kept` says which window
/// that is ([`set_device_window`]): with FullScreen set, exclusive full screen at the display's mode nearest the size
/// (#575), or by default a borderless window over the display ([`FullScreenStyle`], #667). It waits for winit to have
/// listed the displays, as the device waits for the window. It is the window's own, made whether or not the game's
/// interface plays (it was the options screen's, which only the `gui` feature builds).
///
/// Left to winit, which makes the exclusive window as Direct3D 9's exclusive swap chain does (the display switched to
/// the mode, `ChangeDisplaySettingsExW`, and the window over the whole display): the full-screen style
/// `ApplyWindowStyle` (0x00869BD0) sets, WS_POPUP | WS_VISIBLE | WS_SYSMENU (0x90080000).
fn start_device_window(
    mut commands: Commands,
    platform: Res<Platform>,
    startup_size: Res<StartupWindowSize>,
    pacer: Option<Res<crate::frame::fps_limit::FramePacer>>,
    style: Res<FullScreenStyle>,
    mut primary: Query<&mut Window, With<PrimaryWindow>>,
    monitor: Query<&bevy::window::Monitor, With<bevy::window::PrimaryMonitor>>,
) {
    let (Ok(mut window), Ok(monitor)) = (primary.single_mut(), monitor.single()) else {
        return;
    };
    commands.remove_resource::<StartupWindowSize>();
    let asked = paragon_core::gui::panels::options::DisplayMode {
        width: startup_size.0.x,
        height: startup_size.0.y,
        windowed: !platform.0.full_screen,
    };
    let fps_limit = pacer.map_or_default(|p| p.limit());
    apply_window_mode(
        &mut commands,
        &mut window,
        asked,
        style.borderless(),
        fps_limit,
        monitor,
    );
}

/// Makes the first display listed the primary one where none is: Wayland has no primary display, and the window's size,
/// full screen and the options' resolutions are all taken from [`PrimaryMonitor`](bevy::window::PrimaryMonitor).
fn name_primary_monitor(
    mut commands: Commands,
    primary: Query<(), With<bevy::window::PrimaryMonitor>>,
    monitors: Query<Entity, With<bevy::window::Monitor>>,
) {
    if primary.is_empty()
        && let Some(first) = monitors.iter().next()
    {
        commands.entity(first).insert(bevy::window::PrimaryMonitor);
    }
}

/// Applies `mode` to the primary window via core's `device_window` (`WindowedSize::Kept`) and [`set_device_window`],
/// scheduling [`PendingWindowCenter`] for windowed modes so [`position_primary_window`] centers the resized frame
/// with `make_window_position`. Full screen asked `borderless` is a window over the display in its own mode, which
/// needs none of the listed ones: `render::render_scale` renders at the selected resolution and scales it up.
///
/// Shared by both startup ([`start_device_window`]) and runtime Video Options / Alt+Enter changes
/// (`ui::options_menu::apply_display_change`) so initial launch and live resolution switches follow the exact same
/// code path.
pub(crate) fn apply_window_mode(
    commands: &mut Commands,
    window: &mut Mut<Window>,
    mode: paragon_core::gui::panels::options::DisplayMode,
    borderless: bool,
    fps_limit: paragon_types::options::FpsLimit,
    monitor: &bevy::window::Monitor,
) {
    use paragon_core::app::platform::{DeviceWindow, WindowedSize, device_window};
    if borderless && !mode.windowed {
        commands.remove_resource::<PendingWindowCenter>();
        set_borderless(window);
        return;
    }
    let listed = listed_modes(monitor);
    let vsync = crate::frame::fps_limit::is_vsync_present_mode(window.present_mode);
    let target_refresh = crate::frame::fps_limit::preferred_fullscreen_refresh_mhz(
        &listed,
        (mode.width, mode.height),
        monitor.refresh_rate_millihertz,
        fps_limit,
        vsync,
    );
    let device = device_window(mode, WindowedSize::Kept, &listed, target_refresh);
    if device.is_none() {
        // The missing mode logs a warning without writing to the window.
        set_device_window(window.bypass_change_detection(), device, mode);
    } else {
        set_device_window(window, device, mode);
    }
    if matches!(device, Some(DeviceWindow::Windowed { .. })) {
        commands.insert_resource(PendingWindowCenter { wait_frames: 1 });
    } else {
        commands.remove_resource::<PendingWindowCenter>();
    }
}

/// The display's modes as winit lists them, for core's `device_window`. X11 gives a mode the root window's colour depth
/// (24, or 30 with ten bits a channel) in place of the bits per pixel core matches, which are 32 for both.
fn listed_modes(monitor: &bevy::window::Monitor) -> Vec<paragon_core::gui::panels::options::ListedMode> {
    monitor
        .video_modes
        .iter()
        .map(|v| paragon_core::gui::panels::options::ListedMode {
            width: v.physical_size.x,
            height: v.physical_size.y,
            bits: if cfg!(target_os = "linux") { 32 } else { v.bit_depth },
            refresh_millihertz: v.refresh_rate_millihertz,
        })
        .collect()
}

/// The window core's `device_window` answered `asked` with, given to the primary window: windowed at the back buffer's
/// size in pixels, or Bevy's exclusive full screen (`WindowMode::Fullscreen`) on the primary display at the listed
/// mode, which winit finds among the display's modes by its size, depth and rate. None (the display lists no mode of
/// the format) leaves the window as it is.
fn set_device_window(
    window: &mut Window,
    device: Option<paragon_core::app::platform::DeviceWindow>,
    asked: paragon_core::gui::panels::options::DisplayMode,
) {
    use bevy::window::WindowMode;
    use paragon_core::app::platform::DeviceWindow;
    match device {
        Some(DeviceWindow::Windowed { width, height }) => {
            if window.mode != WindowMode::Windowed {
                window.mode = WindowMode::Windowed;
            }
            if (window.resolution.physical_width(), window.resolution.physical_height()) != (width, height) {
                window.resolution.set_physical_resolution(width, height);
            }
        }
        Some(DeviceWindow::FullScreen(m)) => {
            info!(
                "display: full screen {}x{} at {} mHz",
                m.width, m.height, m.refresh_millihertz
            );
            window.mode = exclusive_window_mode(m);
        }
        None => warn!(
            "display: no full-screen mode of the format near {}x{}; the window kept",
            asked.width, asked.height
        ),
    }
}

/// Bevy's borderless full screen on the primary display, given to the primary window.
///
/// On macOS a window that was not full screen enters winit's `simple_fullscreen` (Bevy's default `borderless_game`),
/// whose menu bar never pops down when the mouse hits the top edge. One leaving exclusive full screen is in a Space
/// already, which macOS animates away: it stays there in winit's own borderless mode, as `simple_fullscreen` cannot be
/// entered until the Space is gone.
fn set_borderless(window: &mut Mut<Window>) {
    use bevy::window::{MonitorSelection, WindowMode};
    let borderless = WindowMode::BorderlessFullscreen(MonitorSelection::Primary);
    if window.mode == borderless {
        return;
    }
    info!("display: borderless full screen");
    window.borderless_game = !matches!(window.mode, WindowMode::Fullscreen(..));
    window.mode = borderless;
}

/// Bevy's exclusive full screen on the primary display at a listed mode.
fn exclusive_window_mode(m: paragon_core::gui::panels::options::ListedMode) -> bevy::window::WindowMode {
    use bevy::window::{MonitorSelection, VideoMode, VideoModeSelection, WindowMode};
    WindowMode::Fullscreen(
        MonitorSelection::Primary,
        VideoModeSelection::Specific(VideoMode {
            physical_size: UVec2::new(m.width, m.height),
            bit_depth: m.bits,
            refresh_rate_millihertz: m.refresh_millihertz,
        }),
    )
}

/// The listed mode of a window made exclusive by [`exclusive_window_mode`], None for any other window.
fn exclusive_mode(mode: &bevy::window::WindowMode) -> Option<paragon_core::gui::panels::options::ListedMode> {
    use bevy::window::{VideoModeSelection, WindowMode};
    let WindowMode::Fullscreen(_, VideoModeSelection::Specific(v)) = mode else {
        return None;
    };
    Some(paragon_core::gui::panels::options::ListedMode {
        width: v.physical_size.x,
        height: v.physical_size.y,
        bits: v.bit_depth,
        refresh_millihertz: v.refresh_rate_millihertz,
    })
}

/// The Direct3D 9 runtime's part of an exclusive device across the app's focus (core's `ExclusiveDevice`, #576), which
/// winit's exclusive full screen does not do: the primary window's focus lost with the device exclusive, the display is
/// given back the desktop's mode (Bevy's `WindowMode::Windowed`, winit's `ChangeDisplaySettingsExW(NULL)`) and the
/// window minimised; the focus regained with the device lost, the window is shown again (un-minimised, where the user's
/// alt-tab or taskbar click has not already restored it) and made exclusive at the mode it was lost at, as
/// `ResetDevice` (0x0086B030) resets it with the creation parameters kept and `ApplyWindowStyle` (0x00869BD0) shows it.
/// Bevy's focus is winit's, from WM_SETFOCUS and WM_KILLFOCUS, for the one window the app has, which WM_ACTIVATEAPP's
/// change of the active app comes with.
///
/// Left to Bevy: the device's resources lost and restored around the reset (`ResetDevice`'s resetables, the textures
/// reloaded by `RecoverDevice` 0x00459400): wgpu's surface is reconfigured for the window's new size and nothing else
/// is lost.
fn on_activate_app(
    mut focused: MessageReader<bevy::window::WindowFocused>,
    mut device: Local<paragon_core::app::platform::ExclusiveDevice>,
    mut primary: Query<(Entity, &mut Window), With<PrimaryWindow>>,
) {
    use paragon_core::app::platform::ExclusiveFocus;
    let Ok((entity, mut window)) = primary.single_mut() else {
        return;
    };
    for m in focused.read().filter(|m| m.window == entity) {
        match device.on_activate_app(m.focused, exclusive_mode(&window.mode)) {
            Some(ExclusiveFocus::Leave) => {
                info!("display: focus lost in full screen, the desktop's mode given back");
                window.mode = bevy::window::WindowMode::Windowed;
                window.set_minimized(true);
            }
            Some(ExclusiveFocus::Restore(mode)) => {
                info!(
                    "display: focus regained, full screen {}x{} at {} mHz again",
                    mode.width, mode.height, mode.refresh_millihertz
                );
                window.set_minimized(false);
                window.mode = exclusive_window_mode(mode);
            }
            None => {}
        }
    }
}

/// The platform's cursor clip state ([`paragon_core::app::platform::Platform`]) as the app's resource.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Platform(pub paragon_core::app::platform::Platform);

impl Platform {
    /// The platform as `CreateMainWindow` (0x00416760) leaves it: the full-screen option read, nothing clipped yet.
    pub fn from_options(options: &paragon_core::gui::panels::options::Options) -> Self {
        Self(paragon_core::app::platform::Platform {
            full_screen: options.number("VideoOptions.FullScreen") != 0.0,
            clipped: false,
        })
    }
}

/// `Eclipse::PlatformWin32::PumpMessages` (0x004147B0), the frame's first act: the cursor's clip
/// ([`paragon_core::app::platform::Platform::pump_cursor`]) given to the primary window. The rest is Bevy's and
/// winit's, which run before the frame's schedule: the typed characters cleared (`RawInputWin32::ClearTypedInput`
/// 0x0087EE60: Bevy's keyboard messages are the frame's), the thread's messages peeked, translated and dispatched until
/// none is left (false returned), and WM_QUIT (0x12) asking the worker threads to stop
/// (`ThreadManager::RequestShutdown` 0x004BC3A0) and handing its wParam back as the exit code (true returned): winit's
/// loop exit, Bevy's `AppExit`.
///
/// The clip precedes message dispatch (0x004147CB). Pass events in arrival order to
/// [`paragon_core::app::platform::Platform::on_window_message`] so focus loss can free
/// the cursor for this frame. A focus notification represents activation followed by set/kill focus.
fn pump_messages(
    mut events: MessageReader<bevy::window::WindowEvent>,
    mut platform: ResMut<Platform>,
    mut camera: Option<ResMut<camera::GameCamera>>,
    mut primary: Query<(Entity, &mut CursorOptions), With<PrimaryWindow>>,
) {
    use bevy::window::WindowEvent;
    let Ok((window, mut cursor)) = primary.single_mut() else {
        events.clear();
        return;
    };
    let held = camera.as_ref().is_some_and(|c| c.cursor_held);
    if let Some(mode) = platform.0.pump_cursor(held).map(grab_mode)
        && cursor.grab_mode != mode
    {
        cursor.grab_mode = mode;
    }
    for event in events.read() {
        let (message, follow) = match event {
            WindowEvent::WindowMoved(m) if m.window == window => (WindowMessage::Move, None),
            WindowEvent::WindowResized(m) if m.window == window => (WindowMessage::Size, None),
            WindowEvent::WindowFocused(m) if m.window == window => {
                let focus = if m.focused {
                    WindowMessage::SetFocus
                } else {
                    WindowMessage::KillFocus
                };
                (WindowMessage::Activate(m.focused), Some(focus))
            }
            _ => continue,
        };
        for message in std::iter::once(message).chain(follow) {
            let was_held = camera.as_ref().is_some_and(|c| c.cursor_held);
            let mut held = was_held;
            if let Some(clip) = platform.0.on_window_message(message, &mut held) {
                cursor.grab_mode = grab_mode(clip);
            }
            if was_held
                && !held
                && let Some(game) = camera.as_mut()
            {
                game.cursor_held = false;
                cursor.visible = true;
            }
        }
    }
}

/// Parses a positive `"w,h"` override for `PARAGON_SIZE`.
fn parse_size_override(value: &str) -> Option<UVec2> {
    let (w, h) = value.split_once(',')?;
    let width: u32 = w.trim().parse().ok()?;
    let height: u32 = h.trim().parse().ok()?;
    (width > 0 && height > 0).then_some(UVec2::new(width, height))
}

/// Startup resolution: a valid `PARAGON_SIZE` override when present, else `options.resolution()`.
fn resolve_window_size(options: &paragon_core::gui::panels::options::Options, env_size: Option<&str>) -> UVec2 {
    env_size
        .and_then(parse_size_override)
        .unwrap_or_else(|| options.resolution().into())
}

/// PARAGON_SIZE="w,h", else the game's: DragonAge.ini's resolution
/// (paragon_core::gui::panels::options::Options::resolution, 0x00416760). The interface is drawn unscaled against the
/// window (NoScale) from 1024 by 768 up, and scaled down below that as the engine's view is
/// (paragon_gui::player::view_scale); measured the same as the game's at 1280 by 800 and 1920 by 1080 (the HUD and the
/// inventory), so a window of another size than the game's shows it larger or smaller only as a picture of another size
/// does.
pub(super) fn window_size(options: &paragon_core::gui::panels::options::Options, env_size: Option<&str>) -> UVec2 {
    resolve_window_size(options, env_size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::window::CursorGrabMode;

    fn platform(full_screen: bool, clipped: bool) -> Platform {
        Platform(paragon_core::app::platform::Platform { full_screen, clipped })
    }

    /// +0x5F is `VideoOptions.FullScreen` (client options +0x410, copied by `CreateMainWindow` at 0x00416854); the
    /// option's start value is 1, so a file without it is full screen.
    #[test]
    fn full_screen_is_the_fullscreen_option_and_defaults_on() {
        let read = |text: &str| {
            Platform::from_options(&paragon_core::gui::panels::options::Options::from_texts(
                Some(text),
                None,
            ))
        };
        assert_eq!(read("[VideoOptions]\nFullScreen=0\n"), platform(false, false));
        assert_eq!(read("[VideoOptions]\nFullScreen=1\n"), platform(true, false));
        assert_eq!(read("[VideoOptions]\nResolutionWidth=800\n"), platform(true, false));
    }

    /// A launch for automation shall make its window without the system's focus (bevy_winit then neither activates
    /// the app nor focuses the window), out of the taskbar (on macOS the Dock and the application switcher), and keep
    /// it a window whatever FullScreen says; a player's launch shall be as it was, focused, listed and full screen by
    /// its option.
    #[test]
    fn a_background_launch_makes_an_unfocused_window_that_stays_a_window() {
        let player = create_main_window(UVec2::new(1280, 720), true);
        assert!(player.focused, "a player's window is made focused");
        assert!(!player.skip_taskbar, "a player's game is in the Dock and the taskbar");
        let background = background_window(player.clone());
        assert!(!background.focused);
        assert!(background.skip_taskbar, "an agent's is not there to be picked");
        assert_eq!(background.title, player.title);
        assert_eq!(background.resolution, player.resolution);
        assert_eq!(background.position, player.position);

        let full_screen =
            paragon_core::gui::panels::options::Options::from_texts(Some("[VideoOptions]\nFullScreen=1\n"), None);
        let made = |background: bool| {
            let mut app = App::new();
            add_window_systems(&mut app, &full_screen, UVec2::new(1280, 720), background);
            *app.world().resource::<Platform>()
        };
        assert_eq!(made(false), platform(true, false));
        assert_eq!(made(true), platform(false, false));
    }

    /// The system: the primary window's focus lost (WM_ACTIVATE inactive then WM_KILLFOCUS) ends the orbit's hold
    /// through ReleaseCursor (0x00414700: the cursor shown) and frees the cursor; a focus gained on full screen
    /// confines it.
    #[test]
    fn a_focus_loss_ends_the_orbits_hold_and_shows_the_cursor() {
        let mut app = App::new();
        app.add_message::<bevy::window::WindowEvent>()
            .insert_resource(platform(true, true))
            .insert_resource(camera::GameCamera::default())
            .add_systems(Update, pump_messages);
        app.world_mut().resource_mut::<camera::GameCamera>().cursor_held = true;
        let window = app
            .world_mut()
            .spawn((
                Window::default(),
                CursorOptions {
                    visible: false,
                    grab_mode: CursorGrabMode::Locked,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut()
            .write_message(bevy::window::WindowEvent::WindowFocused(bevy::window::WindowFocused {
                window,
                focused: false,
            }));
        app.update();
        assert!(!app.world().resource::<camera::GameCamera>().cursor_held);
        let options = app.world().get::<CursorOptions>(window).unwrap();
        assert!(options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::None);
        assert!(!app.world().resource::<Platform>().0.clipped);
        app.world_mut()
            .write_message(bevy::window::WindowEvent::WindowFocused(bevy::window::WindowFocused {
                window,
                focused: true,
            }));
        app.update();
        assert_eq!(
            app.world().get::<CursorOptions>(window).unwrap().grab_mode,
            CursorGrabMode::Confined
        );
        assert!(app.world().resource::<Platform>().0.clipped);
    }

    /// `CreateMainWindow` (0x00416760) makes the client area the resolution, the width first and the height second
    /// (MakeWindow 0x00413B10's arguments, pushed at 0x00416821 and 0x00416819).
    #[test]
    fn the_main_window_is_the_resolution_width_by_height() {
        let w = create_main_window(UVec2::new(1600, 900), true);
        assert_eq!((w.resolution.width(), w.resolution.height()), (1600.0, 900.0));
        // The width is not taken for the height, nor the other way round.
        let w = create_main_window(UVec2::new(700, 1000), false);
        assert_eq!((w.resolution.width(), w.resolution.height()), (700.0, 1000.0));
    }

    /// The main window supports free resizing and maximizing (with sensible minimum bounds), while keeping minimize,
    /// close, and centered initial placement.
    #[test]
    fn main_window_is_resizable_and_maximizable() {
        let w = create_main_window(UVec2::new(1600, 900), true);
        assert!(w.resizable);
        assert!(w.enabled_buttons.maximize);
        assert!(w.enabled_buttons.minimize && w.enabled_buttons.close);
        assert_eq!(w.resize_constraints.min_width, 640.0);
        assert_eq!(w.resize_constraints.min_height, 480.0);
        assert_eq!(
            w.position,
            bevy::window::WindowPosition::Centered(bevy::window::MonitorSelection::Primary)
        );
    }

    /// Its title is the string at 0x00AE0758 (`SetWindowTextW` at 0x004168AD), "Dragon Age", not the class name
    /// "DragonAge" (0x00AE0034) that CreateWindowExW was given; whatever the size or the vsync.
    #[test]
    fn the_main_windows_title_is_dragon_age() {
        let w = create_main_window(UVec2::new(1024, 768), false);
        assert_eq!(w.title, MAIN_WINDOW_TITLE);
        assert_eq!(w.title, "Dragon Age");
        assert_eq!(create_main_window(UVec2::new(1600, 900), true).title, MAIN_WINDOW_TITLE);
    }

    fn test_monitor(modes: &[(u32, u32, u32)], scale_factor: f64) -> bevy::window::Monitor {
        bevy::window::Monitor {
            name: Some("Primary".into()),
            physical_width: 1920,
            physical_height: 1080,
            physical_position: IVec2::ZERO,
            refresh_rate_millihertz: Some(60_000),
            scale_factor,
            video_modes: modes
                .iter()
                .map(|&(width, height, hz)| bevy::window::VideoMode {
                    physical_size: UVec2::new(width, height),
                    bit_depth: 32,
                    refresh_rate_millihertz: hz * 1000,
                })
                .collect(),
        }
    }

    fn scaled_window(configured: UVec2, scale_factor: f32) -> Window {
        let mut window = create_main_window(configured, true);
        // Mirror `bevy_winit::system::create_windows`: apply the monitor's DPI scale factor to the physical size.
        window
            .resolution
            .set_scale_factor_and_apply_to_physical_size(scale_factor);
        window
    }

    /// Startup exclusive full screen (`EclipseGame::InitializeGraphics` 0x0040E4F0 -> `StartRenderer` 0x00529C70)
    /// must request the configured startup resolution rather than the DPI-scaled physical window size winit realized:
    /// at 125% scaling with both 1280x720 and 1600x900 listed, a 1280x720 config must pick 1280x720 (#575).
    #[test]
    fn start_device_window_uses_configured_size_on_dpi_scaled_display_for_fullscreen() {
        let configured = UVec2::new(1280, 720);
        let scaled = scaled_window(configured, 1.25);
        assert_eq!(
            (scaled.resolution.physical_width(), scaled.resolution.physical_height()),
            (1600, 900)
        );

        let mut app = App::new();
        app.insert_resource(platform(true, false))
            .insert_resource(StartupWindowSize(configured))
            .insert_resource(FullScreenStyle::new(false))
            .add_systems(Update, start_device_window.run_if(resource_exists::<StartupWindowSize>));
        let window_entity = app.world_mut().spawn((scaled, PrimaryWindow)).id();
        app.world_mut().spawn((
            test_monitor(&[(1280, 720, 60), (1600, 900, 60), (1920, 1080, 60)], 1.25),
            bevy::window::PrimaryMonitor,
        ));

        app.update();

        assert_eq!(
            app.world().get::<Window>(window_entity).unwrap().mode,
            exclusive_window_mode(paragon_core::gui::panels::options::ListedMode {
                width: configured.x,
                height: configured.y,
                bits: 32,
                refresh_millihertz: 60_000,
            })
        );
        assert!(
            app.world().get_resource::<StartupWindowSize>().is_none(),
            "startup size is consumed once applied"
        );

        // Subsequent frames must not re-apply the startup mode after another system changes it.
        app.world_mut().get_mut::<Window>(window_entity).unwrap().mode = bevy::window::WindowMode::Windowed;
        app.update();
        assert_eq!(
            app.world().get::<Window>(window_entity).unwrap().mode,
            bevy::window::WindowMode::Windowed
        );
    }

    /// Wayland lists its displays with none of them primary: the first is made so, and full screen starts on it.
    #[test]
    fn full_screen_starts_where_no_display_is_primary() {
        let mut app = App::new();
        app.insert_resource(platform(true, false))
            .insert_resource(StartupWindowSize(UVec2::new(1920, 1080)))
            .init_resource::<FullScreenStyle>()
            .add_systems(
                Update,
                (
                    name_primary_monitor,
                    start_device_window.run_if(resource_exists::<StartupWindowSize>),
                )
                    .chain(),
            );
        let window = create_main_window(UVec2::new(1920, 1080), true);
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        for _ in 0..2 {
            app.world_mut().spawn(test_monitor(&[(1920, 1080, 60)], 1.0));
        }
        app.update();
        app.update();
        assert_ne!(
            app.world().get::<Window>(window).unwrap().mode,
            bevy::window::WindowMode::Windowed
        );
        let mut primaries = app
            .world_mut()
            .query_filtered::<(), With<bevy::window::PrimaryMonitor>>();
        assert_eq!(primaries.iter(app.world()).count(), 1);
    }

    /// X11 lists its modes with the colour depth, 24 bits: core still finds them.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_mode_listed_by_its_colour_depth_is_a_full_screen_mode() {
        let mut monitor = test_monitor(&[(1920, 1080, 60)], 1.0);
        monitor.video_modes[0].bit_depth = 24;
        let mode = paragon_core::gui::panels::options::full_screen_mode(&listed_modes(&monitor), (1920, 1080), None);
        assert_eq!(mode.map(|m| (m.width, m.height)), Some((1920, 1080)));
    }

    /// Startup windowed mode keeps the configured pixel size (`WindowedSize::Kept`) even when winit scaled the
    /// realized window on creation.
    #[test]
    fn start_device_window_keeps_configured_size_when_windowed_on_dpi_scaled_display() {
        let configured = UVec2::new(1280, 720);
        let mut app = App::new();
        app.insert_resource(platform(false, false))
            .insert_resource(StartupWindowSize(configured))
            .insert_resource(FullScreenStyle::new(false))
            .add_systems(Update, start_device_window.run_if(resource_exists::<StartupWindowSize>));
        let window_entity = app
            .world_mut()
            .spawn((scaled_window(configured, 1.25), PrimaryWindow))
            .id();
        app.world_mut().spawn((
            test_monitor(&[(1280, 720, 60), (1600, 900, 60)], 1.25),
            bevy::window::PrimaryMonitor,
        ));

        app.update();

        let window = app.world().get::<Window>(window_entity).unwrap();
        assert_eq!(window.mode, bevy::window::WindowMode::Windowed);
        assert_eq!(
            (window.resolution.physical_width(), window.resolution.physical_height()),
            (1280, 720)
        );
        assert!(app.world().get_resource::<StartupWindowSize>().is_none());
    }

    /// `start_device_window` must wait for winit to populate the primary monitor before consuming `StartupWindowSize`.
    #[test]
    fn start_device_window_waits_for_primary_monitor_before_consuming_startup_size() {
        let configured = UVec2::new(1280, 720);
        let mut app = App::new();
        app.insert_resource(platform(true, false))
            .insert_resource(StartupWindowSize(configured))
            .insert_resource(FullScreenStyle::new(false))
            .add_systems(Update, start_device_window.run_if(resource_exists::<StartupWindowSize>));
        let window_entity = app
            .world_mut()
            .spawn((scaled_window(configured, 1.5), PrimaryWindow))
            .id();

        app.update();
        assert!(app.world().get_resource::<StartupWindowSize>().is_some());
        assert_eq!(
            app.world().get::<Window>(window_entity).unwrap().mode,
            bevy::window::WindowMode::Windowed
        );

        app.world_mut().spawn((
            test_monitor(&[(1280, 720, 60), (1920, 1080, 60)], 1.5),
            bevy::window::PrimaryMonitor,
        ));
        app.update();
        assert!(app.world().get_resource::<StartupWindowSize>().is_none());
        assert_eq!(
            app.world().get::<Window>(window_entity).unwrap().mode,
            exclusive_window_mode(paragon_core::gui::panels::options::ListedMode {
                width: configured.x,
                height: configured.y,
                bits: 32,
                refresh_millihertz: 60_000,
            })
        );
    }

    /// `PARAGON_SIZE` overrides `DragonAge.ini`'s resolution only when both dimensions parse as positive integers.
    #[test]
    fn resolve_window_size_prefers_valid_paragon_size_over_ini_resolution() {
        let options = paragon_core::gui::panels::options::Options::from_texts(
            Some("[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1080\n"),
            None,
        );
        assert_eq!(resolve_window_size(&options, None), UVec2::new(1920, 1080));
        assert_eq!(resolve_window_size(&options, Some("1280,720")), UVec2::new(1280, 720));
        assert_eq!(
            resolve_window_size(&options, Some(" 1280 , 800 ")),
            UVec2::new(1280, 800)
        );
        for invalid in ["", "1280", "0,720", "1280,0", "1280,abc,720", "1280,720,60"] {
            assert_eq!(
                resolve_window_size(&options, Some(invalid)),
                UVec2::new(1920, 1080),
                "invalid override {invalid:?} falls back to options"
            );
        }
    }

    /// Full screen is a borderless window by default (#667), whatever modes the display lists, and exclusive at a listed
    /// mode where the player asks for it. A change of style reaches a window already full screen.
    #[test]
    fn full_screen_is_borderless_unless_exclusive_is_asked_for() {
        use bevy::window::{MonitorSelection, WindowMode};
        let borderless = WindowMode::BorderlessFullscreen(MonitorSelection::Primary);
        let full_screen = paragon_core::gui::panels::options::DisplayMode {
            width: 1920,
            height: 1080,
            windowed: false,
        };
        let mut app = App::new();
        let window = app.world_mut().spawn(Window::default()).id();
        let mut give = |style: FullScreenStyle, monitor: bevy::window::Monitor| {
            let system = move |mut commands: Commands, mut windows: Query<&mut Window>| {
                apply_window_mode(
                    &mut commands,
                    &mut windows.single_mut().unwrap(),
                    full_screen,
                    style.borderless(),
                    paragon_types::options::FpsLimit::Off,
                    &monitor,
                );
            };
            bevy::ecs::system::RunSystemOnce::run_system_once(app.world_mut(), system).unwrap();
            let window = app.world().get::<Window>(window).unwrap();
            (window.mode, window.borderless_game)
        };

        assert_eq!(
            give(FullScreenStyle::default(), test_monitor(&[], 1.0)),
            (borderless, true)
        );
        let listed = || test_monitor(&[(1920, 1080, 60)], 1.0);
        let (exclusive, _) = give(FullScreenStyle::new(false), listed());
        assert_eq!(
            exclusive_mode(&exclusive).map(|m| (m.width, m.height, m.refresh_millihertz)),
            Some((1920, 1080, 60_000))
        );
        assert_eq!(
            give(FullScreenStyle::default(), listed()),
            (borderless, false),
            "the Space exclusive full screen made is kept"
        );
    }

    /// Losing focus must leave a borderless window in full screen rather than forcing it back to `Windowed`.
    #[test]
    fn borderless_fullscreen_survives_focus_loss() {
        let mut app = App::new();
        app.add_message::<bevy::window::WindowFocused>()
            .add_systems(Update, on_activate_app);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    mode: bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Primary),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: false });
        app.update();
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            bevy::window::WindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Primary)
        );
    }

    /// `capture_desktop_display_size` runs before `start_device_window` switches the primary window into exclusive
    /// full screen, capturing the 1920x1080 desktop mode for `UpdateAspectCorrection` (`0x0086A500`) and keeping it
    /// once exclusive full screen is active.
    #[test]
    fn desktop_display_size_is_captured_before_startup_fullscreen_switch() {
        let configured = UVec2::new(1024, 768);
        let options = paragon_core::gui::panels::options::Options::from_texts(
            Some("[VideoOptions]\nFullScreen=1\nDisableAspectRatioCorrection=1\n"),
            None,
        );
        let mut app = App::new();
        app.add_message::<bevy::window::WindowEvent>()
            .add_message::<bevy::window::WindowFocused>()
            .insert_resource(FullScreenStyle::new(false));
        add_window_systems(&mut app, &options, configured, false);
        assert!(
            app.world()
                .resource::<camera::projection::AspectCorrectionOption>()
                .disabled
        );
        app.world_mut()
            .spawn((create_main_window(configured, true), PrimaryWindow));
        let mon = app
            .world_mut()
            .spawn((
                test_monitor(&[(1024, 768, 60), (1920, 1080, 60)], 1.0),
                bevy::window::PrimaryMonitor,
            ))
            .id();

        app.update();
        assert_eq!(
            app.world().resource::<camera::projection::DesktopDisplaySize>().0,
            UVec2::new(1920, 1080)
        );

        // Once in exclusive full screen, monitor reporting the switched mode must not overwrite DesktopDisplaySize.
        let mut m = app.world_mut().get_mut::<bevy::window::Monitor>(mon).unwrap();
        m.physical_width = 1024;
        m.physical_height = 768;
        app.update();
        assert_eq!(
            app.world().resource::<camera::projection::DesktopDisplaySize>().0,
            UVec2::new(1920, 1080)
        );
    }
}
