use super::*;
use crate::gui::panels::options::{DisplayMode, ListedMode};

/// MakeWindow (0x00413B10) centres the framed rectangle. Signed halves truncate
/// toward zero, even if the window extends past the desktop (#496).
#[test]
fn make_window_0x00413b10_centres_the_whole_window() {
    for (desktop, window, origin) in [
        ([1920, 1080], [1286, 749], [317, 165]),
        ([1920, 1200], [1926, 1229], [-3, -14]),
        ([1920, 1080], [1921, 1081], [0, 0]),
    ] {
        assert_eq!(make_window_position(desktop, window), origin, "{window:?}");
    }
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

/// AcquireGraphicsDriver (0x00865860) needs a listed full-screen mode. Match the
/// nearest size, then the desktop refresh rate (#575).
#[test]
fn full_screen_start_chooses_a_listed_mode() {
    let modes = display();
    for (width, height, available, hz, expected) in [
        (1920, 1080, &modes[..], 144_000, Some(modes[1])),
        (1300, 740, &modes[..], 60_000, Some(modes[2])),
        (1920, 1080, &[], 60_000, None),
    ] {
        let chosen = device_window(mode(width, height, false), WindowedSize::Kept, available, Some(hz));
        assert_eq!(chosen, expected.map(DeviceWindow::FullScreen));
    }
}

/// AcquireGraphicsDriver (0x00865860) keeps a window's requested size, whereas
/// SetDisplayMode (0x0086ADF0) fits a listed mode. ResetDevice (0x00865B40)
/// enforces a 200-pixel minimum independently on each axis.
#[test]
fn windowed_sizes_at_start_and_after_a_mode_change() {
    use WindowedSize::{Kept, Nearest};
    let modes = display();
    for ((w, h), policy, available, hz, (width, height)) in [
        ((1000, 700), Kept, &modes[..], Some(60_000), (1000, 700)),
        ((1000, 700), Nearest, &modes[..], Some(60_000), (1024, 768)),
        ((1000, 700), Nearest, &[], None, (1000, 700)),
        ((100, 150), Kept, &[], None, (200, 200)),
        ((100, 900), Kept, &[], None, (200, 900)),
    ] {
        assert_eq!(
            device_window(mode(w, h, true), policy, available, hz),
            Some(DeviceWindow::Windowed { width, height }),
            "{w}x{h} {policy:?}"
        );
    }
}

/// The window host needs one leave and one restore per exclusive focus cycle.
/// The original resets the lost device with the saved mode (0x0086B030, #576).
#[test]
fn exclusive_focus_restores_the_lost_mode_once_per_cycle() {
    for mode in display() {
        let mut device = ExclusiveDevice::default();
        assert_eq!(device.on_activate_app(false, Some(mode)), Some(ExclusiveFocus::Leave));
        assert_eq!(device.on_activate_app(false, None), None);
        assert_eq!(device.on_activate_app(true, None), Some(ExclusiveFocus::Restore(mode)));
        assert_eq!(device.on_activate_app(true, Some(mode)), None);
        assert_eq!(device.on_activate_app(false, Some(mode)), Some(ExclusiveFocus::Leave));
        assert_eq!(device.on_activate_app(true, None), Some(ExclusiveFocus::Restore(mode)));
    }
}

/// A windowed device shall keep its window and the display its mode across a deactivation and an activation, and
/// nothing is kept as lost.
#[test]
fn windowed_focus_neither_loses_nor_restores_a_device() {
    let mut device = ExclusiveDevice::default();
    assert_eq!(device.on_activate_app(false, None), None);
    assert_eq!(device.on_activate_app(true, None), None);
    assert_eq!(device, ExclusiveDevice::default());
}
