use crate::{camera, grab_mode, ui};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use paragon_core::app::platform::WindowMessage;

pub(super) fn add_window_systems(app: &mut App) {
    app.insert_resource(Platform::from_options(&ui::options::load()))
        .add_systems(First, ((on_window_message, pump_messages).chain(), on_activate_app))
        .add_systems(
            Update,
            (
                make_window_position.run_if(not(resource_exists::<WindowPositioned>)),
                start_device_window.run_if(not(resource_exists::<DeviceWindowStarted>)),
            )
                .chain(),
        );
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
/// The window `MakeWindow` (0x00413B10) makes: the style 0x80CA0000 (pushed at 0x00413BA1), WS_POPUP, WS_CAPTION,
/// WS_SYSMENU and WS_MINIMIZEBOX, with no WS_THICKFRAME and no WS_MAXIMIZEBOX: a title bar with close and minimise,
/// which cannot be resized or maximised; placed at the centre of the desktop's client rectangle. Bevy's `Centered`
/// places it first, by its client area and never past the desktop's corner; [`make_window_position`] then gives it the
/// exe's place, by its whole rectangle, once winit has made it and its frame is known. The window is always made
/// windowed, as `MakeWindow` makes it; FullScreen takes it to exclusive full screen with the device,
/// [`start_device_window`].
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
        resizable: false,
        enabled_buttons: bevy::window::EnabledButtons {
            maximize: false,
            ..default()
        },
        position: bevy::window::WindowPosition::Centered(bevy::window::MonitorSelection::Primary),
        ..default()
    }
}

/// Marker inserted once [`make_window_position`] has centred the primary window.
#[derive(Resource)]
struct WindowPositioned;

/// Marker inserted once [`start_device_window`] has set the primary window's display mode.
#[derive(Resource)]
struct DeviceWindowStarted;

/// `MakeWindow` (0x00413B10)'s place for the primary window ([`paragon_core::app::platform::make_window_position`]),
/// set once winit has made the window: its outer size (the client and the frame and title bar winit gave it, as
/// `AdjustWindowRectEx` gives the exe's) centred on the primary monitor, the desktop window's client rectangle. Bevy's
/// `Centered` centres the client area alone and stops at the monitor's corner, so a window of the desktop's size had
/// its frame on the screen's left edge and its last columns off the right, where the screen's edge pan (`ReadInput`
/// 0x007EE515) could not reach them (#496).
fn make_window_position(
    mut commands: Commands,
    mut primary: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    _main_thread: bevy::ecs::system::NonSendMarker,
) {
    let Ok((entity, mut window)) = primary.single_mut() else {
        return;
    };
    let sizes = bevy::winit::WINIT_WINDOWS.with_borrow(|winit| {
        let made = winit.get_window(entity)?;
        let desktop = made.primary_monitor()?.size().cast::<i32>();
        let outer = made.outer_size().cast::<i32>();
        Some(([desktop.width, desktop.height], [outer.width, outer.height]))
    });
    let Some((desktop, outer)) = sizes else {
        return;
    };
    commands.insert_resource(WindowPositioned);
    let [x, y] = paragon_core::app::platform::make_window_position(desktop, outer);
    window.position = bevy::window::WindowPosition::At(IVec2::new(x, y));
}

/// The device `EclipseGame::InitializeGraphics` (0x0040E4F0) makes once the window is:
/// `IGraphicsInternal::StartRenderer` (0x00529C70) asks `AcquireGraphicsDriver` (0x00865860) for one at the window's
/// size (the options' resolution, or the command line's at +0x210 and +0x214 in its place, 0x0040E5B7 to 0x0040E5CF:
/// `window_size`'s PARAGON_SIZE), windowed unless FullScreen (+0x410, the option
/// [`paragon_core::app::platform::Platform::full_screen`] holds), on the default adapter, the primary display. Core's
/// `device_window` with the start's `WindowedSize::Kept` says which window that is ([`set_device_window`]): with
/// FullScreen set, exclusive full screen at the display's mode nearest the size (#575). It waits for winit to have
/// listed the displays, as the device waits for the window. It is the window's own, made whether or not the game's
/// interface plays (it was the options screen's, which only the `gui` feature builds).
///
/// Left to winit, which makes the full-screen window as Direct3D 9's exclusive swap chain does (the display switched to
/// the mode, `ChangeDisplaySettingsExW`, and the window over the whole display): the full-screen style
/// `ApplyWindowStyle` (0x00869BD0) sets, WS_POPUP | WS_VISIBLE | WS_SYSMENU (0x90080000).
fn start_device_window(
    mut commands: Commands,
    platform: Res<Platform>,
    mut primary: Query<&mut Window, With<PrimaryWindow>>,
    monitor: Query<&bevy::window::Monitor, With<bevy::window::PrimaryMonitor>>,
) {
    let (Ok(mut window), Ok(monitor)) = (primary.single_mut(), monitor.single()) else {
        return;
    };
    commands.insert_resource(DeviceWindowStarted);
    let asked = paragon_core::gui::panels::options::DisplayMode {
        width: window.resolution.physical_width(),
        height: window.resolution.physical_height(),
        windowed: !platform.0.full_screen,
    };
    let device = paragon_core::app::platform::device_window(
        asked,
        paragon_core::app::platform::WindowedSize::Kept,
        &listed_modes(monitor),
        monitor.refresh_rate_millihertz,
    );
    set_device_window(&mut window, device, asked);
}

/// The display's modes as winit lists them, for core's `device_window`.
pub(crate) fn listed_modes(monitor: &bevy::window::Monitor) -> Vec<paragon_core::gui::panels::options::ListedMode> {
    monitor
        .video_modes
        .iter()
        .map(|v| paragon_core::gui::panels::options::ListedMode {
            width: v.physical_size.x,
            height: v.physical_size.y,
            bits: v.bit_depth,
            refresh_millihertz: v.refresh_rate_millihertz,
        })
        .collect()
}

/// The window core's `device_window` answered `asked` with, given to the primary window: windowed at the back buffer's
/// size in pixels, or Bevy's exclusive full screen (`WindowMode::Fullscreen`) on the primary display at the listed
/// mode, which winit finds among the display's modes by its size, depth and rate. None (the display lists no mode of
/// the format) leaves the window as it is.
pub(crate) fn set_device_window(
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

fn set_cursor_grab(cursor: &mut Query<&mut CursorOptions, With<PrimaryWindow>>, mode: CursorGrabMode) {
    for mut options in cursor {
        if options.grab_mode != mode {
            options.grab_mode = mode;
        }
    }
}

/// `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970), the cursor's part
/// ([`paragon_core::app::platform::Platform::on_window_message`]) for the primary window's messages as Bevy reports
/// them: a move or a resize, and a focus change, which winit has from WM_ACTIVATE then WM_SETFOCUS or WM_KILLFOCUS. A
/// hold let go is the orbit's ([`camera::release_cursor`]).
fn on_window_message(
    (mut moved, mut resized, mut focused): (
        MessageReader<bevy::window::WindowMoved>,
        MessageReader<bevy::window::WindowResized>,
        MessageReader<bevy::window::WindowFocused>,
    ),
    mut platform: ResMut<Platform>,
    mut camera: Option<ResMut<camera::GameCamera>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    primary: Query<Entity, With<PrimaryWindow>>,
) {
    let messages = moved
        .read()
        .map(|m| (m.window, WindowMessage::Move))
        .chain(resized.read().map(|m| (m.window, WindowMessage::Size)))
        .chain(focused.read().flat_map(|m| {
            let focus = if m.focused {
                WindowMessage::SetFocus
            } else {
                WindowMessage::KillFocus
            };
            [(m.window, WindowMessage::Activate(m.focused)), (m.window, focus)]
        }));
    for (window, message) in messages {
        if !primary.contains(window) {
            continue;
        }
        let mut held = camera.as_ref().is_some_and(|c| c.cursor_held);
        let mode = platform.0.on_window_message(message, &mut held).map(grab_mode);
        if let Some(game) = camera.as_mut().filter(|c| c.cursor_held && !held) {
            camera::release_cursor(game, platform.0, &mut cursor);
        }
        if let Some(mode) = mode {
            set_cursor_grab(&mut cursor, mode);
        }
    }
}

/// `Eclipse::PlatformWin32::PumpMessages` (0x004147B0), the frame's first act: the cursor's clip
/// ([`paragon_core::app::platform::Platform::pump_cursor`]) given to the primary window. The rest is Bevy's and
/// winit's, which run before the frame's schedule: the typed characters cleared (`RawInputWin32::ClearTypedInput`
/// 0x0087EE60: Bevy's keyboard messages are the frame's), the thread's messages peeked, translated and dispatched until
/// none is left (false returned), and WM_QUIT (0x12) asking the worker threads to stop
/// (`ThreadManager::RequestShutdown` 0x004BC3A0) and handing its wParam back as the exit code (true returned): winit's
/// loop exit, Bevy's `AppExit`.
fn pump_messages(
    mut platform: ResMut<Platform>,
    camera: Option<Res<camera::GameCamera>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let held = camera.is_some_and(|c| c.cursor_held);
    if let Some(mode) = platform.0.pump_cursor(held).map(grab_mode) {
        set_cursor_grab(&mut cursor, mode);
    }
}

/// PARAGON_SIZE="w,h", else the game's: DragonAge.ini's resolution
/// (paragon_core::gui::panels::options::Options::resolution, 0x00416760). The interface is drawn unscaled against the
/// window (NoScale) from 1024 by 768 up, and scaled down below that as the engine's view is
/// (paragon_gui::player::view_scale); measured the same as the game's at 1280 by 800 and 1920 by 1080 (the HUD and the
/// inventory), so a window of another size than the game's shows it larger or smaller only as a picture of another size
/// does.
pub(super) fn window_size() -> UVec2 {
    std::env::var("PARAGON_SIZE")
        .ok()
        .and_then(|s| {
            let v: Vec<u32> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            (v.len() == 2).then(|| UVec2::new(v[0], v[1]))
        })
        .unwrap_or_else(|| ui::options::load().resolution().into())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The system: the primary window's focus lost (WM_ACTIVATE inactive then WM_KILLFOCUS) ends the orbit's hold
    /// through ReleaseCursor (0x00414700: the cursor shown) and frees the cursor; a focus gained on full screen
    /// confines it.
    #[test]
    fn a_focus_loss_ends_the_orbits_hold_and_shows_the_cursor() {
        let mut app = App::new();
        app.add_message::<bevy::window::WindowMoved>()
            .add_message::<bevy::window::WindowResized>()
            .add_message::<bevy::window::WindowFocused>()
            .insert_resource(platform(true, true))
            .insert_resource(camera::GameCamera::default())
            .add_systems(Update, on_window_message);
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
            .write_message(bevy::window::WindowFocused { window, focused: false });
        app.update();
        assert!(!app.world().resource::<camera::GameCamera>().cursor_held);
        let options = app.world().get::<CursorOptions>(window).unwrap();
        assert!(options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::None);
        assert!(!app.world().resource::<Platform>().0.clipped);
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: true });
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

    /// MakeWindow (0x00413B10) gives CreateWindowExW the style 0x80CA0000 (0x00413BA1): no WS_THICKFRAME (0x40000) and
    /// no WS_MAXIMIZEBOX (0x10000), so the window cannot be resized or maximised; close and minimise stay; centred.
    #[test]
    fn make_window_0x00413b10_cannot_be_resized_or_maximised() {
        let w = create_main_window(UVec2::new(1600, 900), true);
        assert!(!w.resizable);
        assert!(!w.enabled_buttons.maximize);
        assert!(w.enabled_buttons.minimize && w.enabled_buttons.close);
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
}
