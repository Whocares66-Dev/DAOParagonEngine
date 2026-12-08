use super::*;
use crate::gui::panels::options::{DisplayMode, ListedMode};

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

/// With FullScreen set, the start (StartRenderer 0x00529C70 -> AcquireGraphicsDriver 0x00865860) shall make the
/// device an exclusive full-screen one at the display's mode nearest the asked size, at the refresh nearest the
/// desktop's, never a window (#575).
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

/// A full-screen device shall not be asked where the display lists no mode of the format: the window is left as it
/// is.
#[test]
fn a_full_screen_device_with_no_mode_listed_asks_nothing() {
    assert_eq!(
        device_window(mode(1920, 1080, false), WindowedSize::Kept, &[], Some(60_000)),
        None
    );
}

/// AcquireGraphicsDriver 0x00865860 shall keep a windowed start's size as asked (its size option 1), not the
/// display's nearest mode.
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

/// SetDisplayMode 0x0086ADF0 shall give a windowed device the display's mode nearest the asked size (its size
/// option 2), and the asked size where the display lists none.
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

/// When the app is deactivated with an exclusive full-screen device, the device shall be lost: the display given
/// back the desktop's mode and the window minimised (the Direct3D 9 runtime for a device without
/// D3DCREATE_NOWINDOWCHANGES, ChooseBehaviorFlags 0x00865610), its mode kept (#576).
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

/// A reactivation followed by a deactivation (both within one frame's messages, or apart) shall lose the device
/// again at the mode it was reset at.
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
