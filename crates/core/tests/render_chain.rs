//! The renderer chain's contracts, through core's public API: the shadow maps' flag and the options that change it, the
//! screenshot's file and the queue that writes it. Each test is named for the exe function
//! whose behaviour it holds and cites the instruction that sets it.
//!
//! `SaveQueuedScreenshots` 0x0045A500 reads its queue through bounds-checked accessors whose guards (the queue's pointer and the
//! length against the index) always pass inside the loop: 0x0045A541 0x0045A551 0x0045A576 0x0045A582 0x0045A593 0x0045A5B4
//! 0x0045A5C0 0x0045A5D9 0x0045A5E5 0x0045A5F9 0x0045A605 0x0045A689 0x0045A695 0x0045A6B5 0x0045A6C1 0x0045A6D6 0x0045A6E2
//! 0x0045A6F3 0x0045A6FF 0x0045A716 0x0045A722 0x0045A72F 0x0045A73B. The Rust queue has no such guards, so a request is always
//! the one queued at that place, which `save_queued_0x0045a500_writes_each_request_in_order` pins.

use paragon_core::panels::options::Options;
use paragon_core::screenshot::{ImageFormat, LocalTime, Queue, Request, Save, file_name, user_path};
use paragon_core::shadow_maps::ShadowMaps;
use std::path::PathBuf;

fn options(shadows: &str, detail: &str) -> Options {
    Options::from_texts(
        Some(&format!(
            "[VideoOptions]\nEnableShadows={shadows}\nGraphicsDetailLevel={detail}\n"
        )),
        None,
    )
}

/// Renderer::ShadowMaps::SetEnabled 0x00451800: nonzero sets the flag (0x00451807), zero clears it (0x00451805 taken, 0x0045180F).
#[test]
fn renderer_shadow_maps_set_enabled_0x00451800_sets_and_clears_the_flag() {
    let mut maps = ShadowMaps::at_start(&options("0", "2"));
    assert!(!maps.enabled());
    maps.set_enabled(true);
    assert!(maps.enabled());
    maps.set_enabled(false);
    assert!(!maps.enabled());
}

/// CClientOptions::ApplyChangedOptions 0x005E1370: a changed EnableShadows reaches the flag at once (0x005E18CD calls 0x00451800
/// with the option's byte), where it was read only at the start before.
#[test]
fn client_options_apply_changed_options_0x005e1370_flips_the_flag_with_the_shadows_option() {
    let mut maps = ShadowMaps::at_start(&options("1", "2"));
    assert!(maps.enabled());
    maps.apply_changed_options(&options("0", "2"));
    assert!(!maps.enabled(), "0x00451805: EnableShadows turned off clears the flag");
    maps.apply_changed_options(&options("1", "2"));
    assert!(maps.enabled(), "0x00451807: turned on sets it");
}

/// SetGraphicsDetailLevel 0x00458EB0: a changed level sets the flag for any level but 0 and clears it for 0, whatever
/// EnableShadows says, and the maps are given the level; ApplyChangedOptions (0x005E1B7C) runs it after the shadows option's own.
#[test]
fn set_graphics_detail_level_0x00458eb0_sets_the_flag_by_the_level_not_the_option() {
    let mut maps = ShadowMaps::at_start(&options("0", "0"));
    assert!(!maps.enabled());
    maps.apply_changed_options(&options("0", "3"));
    assert!(
        maps.enabled(),
        "the level changed to 3: shadows on though the option says off"
    );
    assert_eq!(maps.detail(), 3);
    maps.apply_changed_options(&options("0", "0"));
    assert!(!maps.enabled());
    assert_eq!(maps.detail(), 0);
    maps.apply_changed_options(&options("1", "0"));
    assert!(maps.enabled(), "only the option changed: it decides");
    // Both changed at once: the level's store is the later one.
    maps.apply_changed_options(&options("0", "2"));
    assert!(maps.enabled(), "both changed: the level's flag wins");
}

/// ApplyChangedOptions 0x005E1370: an option that did not change leaves the flag where a later SetEnabled put it.
#[test]
fn client_options_apply_changed_options_0x005e1370_leaves_unchanged_options_alone() {
    let mut maps = ShadowMaps::at_start(&options("1", "2"));
    maps.set_enabled(false);
    maps.apply_changed_options(&options("1", "2"));
    assert!(!maps.enabled());
}

fn time() -> LocalTime {
    LocalTime {
        year: 2026,
        month: 11,
        day: 7,
        hour: 9,
        minute: 5,
        second: 3,
        millisecond: 42,
    }
}

/// GameModeController::HandleMessage_TakeScreenshotMessage 0x00642050: the player's screenshot is `Screenshot`, the local time to
/// the millisecond (0x00642505) and `.jpg`, in the documents' Screenshots\User folder (0x00642094, SetUpFileAliases 0x0040FBD0).
#[test]
fn take_screenshot_message_0x00642050_names_the_file_by_the_local_time() {
    assert_eq!(file_name(&time(), 0), "Screenshot20261107090503042.jpg");
    let path = user_path(&PathBuf::from("docs"), &time(), 0);
    assert_eq!(
        path,
        ["docs", "Screenshots", "User", "Screenshot20261107090503042.jpg"]
            .iter()
            .collect::<PathBuf>()
    );
}

/// HandleMessage_TakeScreenshotMessage 0x00642050: a message that names a story event (0x0064244A) is named by the event's id
/// (0x00642499) instead of the time.
#[test]
fn take_screenshot_message_0x00642050_a_story_event_names_the_file_by_its_id() {
    assert_eq!(file_name(&time(), 17), "Screenshot_17.jpg");
}

/// ToD3DXImageFileFormat 0x00876680 by the request's format: the extensions of the engine's formats 0 to 4.
#[test]
fn to_d3dx_image_file_format_0x00876680_has_five_formats() {
    let all = [
        ImageFormat::Bmp,
        ImageFormat::Tga,
        ImageFormat::Dds,
        ImageFormat::Png,
        ImageFormat::Jpg,
    ];
    let names: Vec<_> = all.iter().map(|f| f.extension()).collect();
    assert_eq!(names, ["bmp", "tga", "dds", "png", "jpg"]);
}

fn request(name: &str) -> Request {
    Request {
        path: name.into(),
        format: ImageFormat::Jpg,
    }
}

/// Renderer::QueueScreenshot 0x0045A4F0 and SaveQueuedScreenshots 0x0045A500: a renderer with no surface of its own writes the
/// frame (0x0045A56E taken, the driver's SaveToFile 0x0045A7A6), each request in the order queued, and then the queue is empty
/// (0x0045A7C1): the player's key writes a file.
#[test]
fn save_queued_0x0045a500_writes_each_request_in_order() {
    let mut queue = Queue::default();
    queue.queue_screenshot(request("a.jpg"));
    queue.queue_screenshot(request("b.jpg"));
    assert_eq!(queue.len(), 2);
    let saves = queue.save_queued_screenshots::<u32>(None);
    assert_eq!(saves, [Save::Frame(request("a.jpg")), Save::Frame(request("b.jpg"))]);
    assert!(queue.is_empty(), "the queue is cleared after the frame");
    assert!(queue.save_queued_screenshots::<u32>(None).is_empty());
}

/// SaveQueuedScreenshots 0x0045A500: a renderer that draws to a texture of its own (slot 0x28 nonzero, 0x0045A56E not taken)
/// writes that surface, through the driver's SaveToFileOther (0x0045A65F), not the frame.
#[test]
fn save_queued_0x0045a500_an_offscreen_renderer_writes_its_own_target() {
    let mut queue = Queue::default();
    queue.queue_screenshot(request("portrait.jpg"));
    let saves = queue.save_queued_screenshots(Some(&7u32));
    assert_eq!(saves, [Save::Surface(7, request("portrait.jpg"))]);
    assert!(queue.is_empty());
}
