//! Contracts of the device's reset as the options give it, through core's public API. Each test is named for the exe
//! function whose behaviour it holds.

use paragon_core::panels::options::Options;

/// D3DGraphicsDriverManager::ResetDevice 0x00865B40: the presentation interval follows `VideoOptions.UseVSync` each reset
/// (0x00865B83): the display's refresh when it is set, immediate when it is not, so a change of the option is a change of the
/// interval at the next apply (`ApplyVideoSelections` 0x005DEE10, from the save at OK).
#[test]
fn reset_device_0x00865b40_takes_the_vsync_from_the_options_each_time() {
    let mut options = Options::from_texts(None, None);
    options.set("VideoOptions.UseVSync", "1");
    options.commit();
    assert!(options.vsync());
    options.set("VideoOptions.UseVSync", "0");
    options.commit();
    assert!(!options.vsync());
}

/// 0x00865B40: a windowed device's back buffer is at least 200 by 200 (0x00865BBA, 0x00865BC2).
#[test]
fn reset_device_0x00865b40_keeps_the_back_buffer_at_least_two_hundred_square() {
    let mut options = Options::from_texts(None, None);
    options.set("VideoOptions.ResolutionWidth", "100");
    options.set("VideoOptions.ResolutionHeight", "768");
    assert_eq!(options.resolution(), (200, 768));
    options.set("VideoOptions.ResolutionWidth", "1280");
    options.set("VideoOptions.ResolutionHeight", "150");
    assert_eq!(options.resolution(), (1280, 200));
}
