//! Screenshots: where a taken one is written and what it is called, and the renderer's queue of those waiting to be written.
//!
//! A screenshot is a request the renderer holds until its frame is done: `IGraphicsInternal::RequestScreenshot` (0x00527F90)
//! hands it to the renderer's `QueueScreenshot` (0x0045A4F0, a push on the queue at `Renderer` +0x2C), and `SaveQueuedScreenshots`
//! (0x0045A500, from `IGraphicsInternal::SaveScreenshots` 0x005284E0 after the frame) writes each in the order queued and empties
//! the queue (`ShaderParameterList::Clear` 0x0045A410, 0x0045A7C1).
//!
//! The player's key sends `TakeScreenshotMessage`, whose handler (`GameModeController::HandleMessage_TakeScreenshotMessage`,
//! 0x00642050) names the file: the folder of the file alias `SCREENSHOTS_USER` (0x00642094; `SetUpFileAliases` 0x0040F000 makes
//! it the documents' `Screenshots\User\`, 0x0040FBD0), created if it is not there (0x006422BB), then the file `Screenshot`
//! (0x00AD0B10) and the local time as `%04d%02d%02d%02d%02d%02d%03d` (year, month, day, hour, minute, second, millisecond:
//! 0x00642505), or `_<id>` where the message names a story event (0x00642499), then `.jpg` (0x00AD0B30), the image format 4 the
//! request carries (the table of `D3DDriver::ToD3DXImageFileFormat` 0x00876680: 0 BMP, 1 TGA, 2 DDS, 3 PNG, 4 JPG).

use std::path::{Path, PathBuf};

/// The folder under the documents' `Dragon Age` of the file alias `SCREENSHOTS_USER` (0x0040FBD0, the string at 0x00ADFB7C).
pub const USER_FOLDER: [&str; 2] = ["Screenshots", "User"];

/// The image formats a request names (0x00876680's table, the engine's own numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Bmp,
    Tga,
    Dds,
    Png,
    Jpg,
}

impl ImageFormat {
    /// The file extension each is saved with.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Bmp => "bmp",
            Self::Tga => "tga",
            Self::Dds => "dds",
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }
}

/// The local time `GetLocalTime` gives (0x00642424), as the name uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub millisecond: u16,
}

/// The file's name for a screenshot the player took (`story_event` 0) or one a story event asked for (its id): 0x00642450 onward.
pub fn file_name(time: &LocalTime, story_event: i32) -> String {
    let extension = ImageFormat::Jpg.extension();
    if story_event != 0 {
        // 0x00642499: the prefix, `_`, the event's id.
        format!("Screenshot_{story_event}.{extension}")
    } else {
        // 0x00642505: the prefix and the time to the millisecond.
        format!(
            "Screenshot{:04}{:02}{:02}{:02}{:02}{:02}{:03}.{extension}",
            time.year, time.month, time.day, time.hour, time.minute, time.second, time.millisecond
        )
    }
}

/// The path of a screenshot the player took: the alias folder, then the file (`%ls%ls`, 0x0064254F).
pub fn user_path(documents: &Path, time: &LocalTime, story_event: i32) -> PathBuf {
    let mut path = documents.to_path_buf();
    path.extend(USER_FOLDER);
    path.push(file_name(time, story_event));
    path
}

/// One request: where to write and in what format (the queue entry's path at +0x04, its format).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub path: PathBuf,
    pub format: ImageFormat,
}

/// What `SaveQueuedScreenshots` does with one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Save<S> {
    /// The back buffer, through the driver's `SaveToFile` (vtable +0x150, 0x0045A7A6): the request has no surface of its own.
    Frame(Request),
    /// The renderer's own surface, through the driver's `SaveToFileOther` (vtable +0x154, 0x0045A65F): a renderer that draws to
    /// a texture (a portrait's) writes that texture, not the frame.
    Surface(S, Request),
}

/// The queue a renderer holds (`Renderer` +0x2C).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queue(Vec<Request>);

impl Queue {
    /// `Renderer::QueueScreenshot` (0x0045A4F0): the request is pushed on the end.
    pub fn queue_screenshot(&mut self, request: Request) {
        self.0.push(request);
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `Renderer::SaveQueuedScreenshots` (0x0045A500): each request in the order queued is written, from the renderer's own
    /// surface where it has one (its slot 0x28 is nonzero, 0x0045A56E) and from the frame where it has none; then the queue is
    /// cleared (0x0045A7C1). The element guards of the loop (the queue's pointer and its length against the index, at
    /// 0x0045A541 and 0x0045A551 and each access after) always pass inside it.
    pub fn save_queued_screenshots<S: Clone>(&mut self, surface: Option<&S>) -> Vec<Save<S>> {
        std::mem::take(&mut self.0)
            .into_iter()
            .map(|request| match surface {
                Some(surface) => Save::Surface(surface.clone(), request),
                None => Save::Frame(request),
            })
            .collect()
    }
}

/// A centred rectangle of the window: the full height, from `x`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rectangle {
    pub x: u32,
    pub width: u32,
    pub height: u32,
}

/// 0x005273B0's rectangle for a window: none at 16:9 or narrower. The compare is of two floats, so 1920x1080 is out
/// (0x00527414, 0x0052741C; the constant 0x00AF6C68 is 16/9 as a float).
pub fn rectangle(width: u32, height: u32) -> Option<Rectangle> {
    if height == 0 || width as f32 / height as f32 <= 16f32 / 9f32 {
        return None;
    }
    // Truncated, and each half on its own (0x0052742D..0x0052744F).
    let boxed = (f64::from(height as f32) * 16.0 / 9.0) as u32;
    Some(Rectangle {
        x: (width >> 1) - boxed / 2,
        width: boxed,
        height,
    })
}

/// `CClientOptions::GetGamma` (0x005DDB00): the option's slider value as the gamma.
pub fn gamma_of_slider(x: f32) -> f32 {
    if x < 0.5 { x + 0.5 } else { (x - 0.5) * 4.0 + 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `SaveQueuedScreenshots` 0x0045A500 reads its queue through bounds-checked accessors whose guards (the queue's pointer and the
    // length against the index) always pass inside the loop: 0x0045A541 0x0045A551 0x0045A576 0x0045A582 0x0045A593 0x0045A5B4
    // 0x0045A5C0 0x0045A5D9 0x0045A5E5 0x0045A5F9 0x0045A605 0x0045A689 0x0045A695 0x0045A6B5 0x0045A6C1 0x0045A6D6 0x0045A6E2
    // 0x0045A6F3 0x0045A6FF 0x0045A716 0x0045A722 0x0045A72F 0x0045A73B. The Rust queue has no such guards, so a request is always
    // the one queued at that place, which `save_queued_0x0045a500_writes_each_request_in_order` pins.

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

    /// IGraphicsInternal::EndFrame 0x00528BB0: a deferred screenshot is queued (`QueueScreenshot` at 0x00528E0D) and the
    /// queue written at once (slot +0x90, `SaveScreenshots` 0x005284E0, at 0x00528E2D), before the movies are drawn
    /// (0x00528E5E); the request is cleared (0x00528E3A to 0x00528E56), so it is one picture, and the frame's end has
    /// nothing left to write.
    #[test]
    fn end_frame_0x00528bb0_writes_a_deferred_screenshot_at_once_and_only_once() {
        let mut queue = Queue::default();
        let deferred = Request {
            path: "screen.dds".into(),
            format: ImageFormat::Dds,
        };
        queue.queue_screenshot(deferred.clone());
        let before_the_movies = queue.save_queued_screenshots::<u32>(None);
        assert_eq!(before_the_movies, [Save::Frame(deferred)]);
        assert!(queue.is_empty(), "0x00528E2D: nothing waits for the frame's end");
        // The next frame: the request was cleared, so nothing is queued and nothing written.
        assert!(queue.save_queued_screenshots::<u32>(None).is_empty());
    }

    /// IGraphicsInternal::EndFrame 0x00528BB0: with no deferred screenshot the queue is written once, after the frame is
    /// drawn (slot +0x90 at 0x00528F05, past `EndRender` 0x00528EAE): the requests made since the last frame's end, in
    /// the order made, and a request made after it waits for the next frame's.
    #[test]
    fn end_frame_0x00528bb0_writes_the_queue_after_the_frame_each_request_on_one_frame() {
        let mut queue = Queue::default();
        queue.queue_screenshot(request("first.jpg"));
        queue.queue_screenshot(request("second.jpg"));
        let frame = queue.save_queued_screenshots::<u32>(None);
        assert_eq!(
            frame,
            [Save::Frame(request("first.jpg")), Save::Frame(request("second.jpg"))]
        );
        queue.queue_screenshot(request("third.jpg"));
        assert_eq!(queue.len(), 1, "it waits for the next frame's end");
        let next = queue.save_queued_screenshots::<u32>(None);
        assert_eq!(next, [Save::Frame(request("third.jpg"))]);
        assert!(queue.save_queued_screenshots::<u32>(None).is_empty());
    }

    #[test]
    fn none_at_sixteen_nine_or_narrower() {
        for (w, h) in [(1920, 1080), (2560, 1440), (1280, 720), (1920, 1200), (1024, 768)] {
            assert_eq!(rectangle(w, h), None, "{w}x{h}");
        }
        // One pixel past 16:9 is wider: the whole 16:9 width, from 0.
        assert_eq!(
            rectangle(1921, 1080),
            Some(Rectangle {
                x: 0,
                width: 1920,
                height: 1080
            })
        );
    }

    #[test]
    fn a_wider_window_gets_its_full_height_and_the_height_s_sixteen_ninths_truncated() {
        assert_eq!(rectangle(2560, 1080).map(|r| (r.width, r.height)), Some((1920, 1080)));
        // 768 * 16 / 9 is 1365.33.
        assert_eq!(rectangle(1366, 768).map(|r| (r.width, r.height)), Some((1365, 768)));
        assert_eq!(rectangle(3440, 1440).map(|r| (r.width, r.height)), Some((2560, 1440)));
    }

    #[test]
    fn a_wider_window_is_centred_by_halving_each_part() {
        assert_eq!(
            rectangle(2560, 1080),
            Some(Rectangle {
                x: 320,
                width: 1920,
                height: 1080
            })
        );
        assert_eq!(rectangle(3440, 1440).map(|r| (r.x, r.width)), Some((440, 2560)));
        // The window's half 683, the box's 682: from 1, not from (1366 - 1365) / 2 = 0.
        assert_eq!(rectangle(1366, 768).map(|r| (r.x, r.width)), Some((1, 1365)));
        // An odd window: 2561 >> 1 is 1280, less the box's 960.
        assert_eq!(rectangle(2561, 1080).map(|r| (r.x, r.width)), Some((320, 1920)));
    }

    #[test]
    fn the_slider_runs_from_a_half_to_three_through_gamma_one_at_its_default() {
        assert_eq!(gamma_of_slider(0.5), 1.0);
        assert_eq!(gamma_of_slider(0.0), 0.5);
        assert_eq!(gamma_of_slider(1.0), 3.0);
        assert!(gamma_of_slider(0.25) < 1.0);
    }
}
