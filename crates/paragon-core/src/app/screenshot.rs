//! Screenshots: where a taken one is written and what it is called, and the renderer's queue of those waiting to be
//! written.
//!
//! A screenshot is a request the renderer holds until its frame is done: `IGraphicsInternal::RequestScreenshot`
//! (0x00527F90) hands it to the renderer's `QueueScreenshot` (0x0045A4F0, a push on the queue at `Renderer` +0x2C), and
//! `SaveQueuedScreenshots` (0x0045A500, from `IGraphicsInternal::SaveScreenshots` 0x005284E0 after the frame) writes
//! each in the order queued and empties the queue (`ShaderParameterList::Clear` 0x0045A410, 0x0045A7C1).
//!
//! The player's key sends `TakeScreenshotMessage`, whose handler
//! (`GameModeController::HandleMessage_TakeScreenshotMessage`, 0x00642050) names the file: the folder of the file alias
//! `SCREENSHOTS_USER` (0x00642094; `SetUpFileAliases` 0x0040F000 makes it the documents' `Screenshots\User\`,
//! 0x0040FBD0), created if it is not there (0x006422BB), then the file `Screenshot` (0x00AD0B10) and the local time as
//! `%04d%02d%02d%02d%02d%02d%03d` (year, month, day, hour, minute, second, millisecond: 0x00642505), or `_<id>` where
//! the message names a story event (0x00642499), then `.jpg` (0x00AD0B30), the image format 4 the request carries (the
//! table of `D3DDriver::ToD3DXImageFileFormat` 0x00876680: 0 BMP, 1 TGA, 2 DDS, 3 PNG, 4 JPG).

use std::path::{Path, PathBuf};

/// The folder under the documents' `Dragon Age` of the file alias `SCREENSHOTS_USER` (0x0040FBD0, the string at
/// 0x00ADFB7C).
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

/// The file's name for a screenshot the player took (`story_event` 0) or one a story event asked for (its id):
/// 0x00642450 onward.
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
    /// The back buffer, through the driver's `SaveToFile` (vtable +0x150, 0x0045A7A6): the request has no surface of
    /// its own.
    Frame(Request),
    /// The renderer's own surface, through the driver's `SaveToFileOther` (vtable +0x154, 0x0045A65F): a renderer that
    /// draws to a texture (a portrait's) writes that texture, not the frame.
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

    /// `Renderer::SaveQueuedScreenshots` (0x0045A500): each request in the order queued is written, from the renderer's
    /// own surface where it has one (its slot 0x28 is nonzero, 0x0045A56E) and from the frame where it has none; then
    /// the queue is cleared (0x0045A7C1). The element guards of the loop (the queue's pointer and its length against
    /// the index, at 0x0045A541 and 0x0045A551 and each access after) always pass inside it.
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

/// The frame `IGraphicsInternal::RenderFrame` draws: [`render_frame`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderFrame {
    /// World rendering is off (the byte +0x16C, 0x0052A624): the frame is the loading task's, the interface's movies
    /// alone (`UpdateAndRenderLoadingGUITask::Execute` 0x00528940), and `RenderFrame` returns with nothing drawn or
    /// written.
    LoadingGui,
    /// The renderer's movie player plays (0x0052A70A): the movie, the interface's movies over it, the overlay scene and
    /// the console (0x0052A726 to 0x0052A74F), and no world.
    Movie,
    /// The frame's end, `EndFrame` 0x00528BB0 (slot +0x58 at 0x0052A78C): the scenes and all that is over them.
    EndFrame,
}

/// `Eclipse::IGraphicsInternal::RenderFrame` 0x0052A600: which frame is drawn. `world_off` is the graphics' byte
/// +0x16C, which a scene with the world-off bit sets while it is shown (`GUIScene`'s slot +0x98 call, put back at
/// 0x00A55932) and is tested first (0x0052A62B); `movie_playing` is the renderer's movie player's `IsPlaying`
/// (0x00468480, the renderer's slot +0x34 then the player's slot +0x20, 0x0052A6EF to 0x0052A70E), read only with the
/// world on.
///
/// Left to Bevy and wgpu, which have their own: the wait for the render thread (0x0052A63A, 0x0052A712: pipelined
/// rendering, the app's frame.rs), the loading task's making, queueing, removal and deletion (0x0052A63F to 0x0052A6CC:
/// the loading screen is drawn by the frame's own interface pass), the driver's choice by thread (0x0052A6D8,
/// 0x0052A737, 0x0052A790), the device's loss and reset (0x0052A6E2), the device's scene begun and ended (0x0052A722,
/// 0x0052A75F), the back buffer bound again (0x0052A73E) and the present (0x0052A77C).
pub fn render_frame(world_off: bool, movie_playing: bool) -> RenderFrame {
    if world_off {
        RenderFrame::LoadingGui
    } else if movie_playing {
        RenderFrame::Movie
    } else {
        RenderFrame::EndFrame
    }
}

impl RenderFrame {
    /// The queued screenshots are written in this frame (slot +0x90, `SaveScreenshots` 0x005284E0): at the movie
    /// frame's end (0x0052A76B) and in `EndFrame`, and not while the loading task draws, when a request waits in the
    /// queue for the first frame after the world is back on.
    pub fn saves_screenshots(self) -> bool {
        self != Self::LoadingGui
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

    /// GameModeController::HandleMessage_TakeScreenshotMessage 0x00642050: the player's screenshot is `Screenshot`, the
    /// local time to the millisecond (0x00642505) and `.jpg`, in the documents' Screenshots\User folder (0x00642094,
    /// SetUpFileAliases 0x0040FBD0). A message that names a story event (0x0064244A) is named by the event's id
    /// (0x00642499) instead of the time.
    #[test]
    fn take_screenshot_message_0x00642050_names_the_file_by_the_local_time() {
        assert_eq!(file_name(&time(), 0), "Screenshot20261107090503042.jpg");
        assert_eq!(file_name(&time(), 17), "Screenshot_17.jpg");
        let path = user_path(&PathBuf::from("docs"), &time(), 0);
        assert_eq!(
            path,
            ["docs", "Screenshots", "User", "Screenshot20261107090503042.jpg"]
                .iter()
                .collect::<PathBuf>()
        );
    }

    fn request(name: &str) -> Request {
        Request {
            path: name.into(),
            format: ImageFormat::Jpg,
        }
    }

    /// QueueScreenshot (0x0045A4F0) and SaveQueuedScreenshots (0x0045A500)
    /// preserve order and format, consume the batch once and use the renderer's surface if present.
    #[test]
    fn save_queued_0x0045a500_drains_each_batch_to_the_renderers_target() {
        let mut queue = Queue::default();
        let dds = Request {
            path: "screen.dds".into(),
            format: ImageFormat::Dds,
        };
        for (batch, surface, expected) in [
            (
                vec![request("a.jpg"), request("b.jpg")],
                None,
                vec![Save::Frame(request("a.jpg")), Save::Frame(request("b.jpg"))],
            ),
            (
                vec![request("third.jpg")],
                None,
                vec![Save::Frame(request("third.jpg"))],
            ),
            (vec![dds.clone()], None, vec![Save::Frame(dds)]),
            (
                vec![request("portrait.jpg")],
                Some(7u32),
                vec![Save::Surface(7, request("portrait.jpg"))],
            ),
        ] {
            for request in batch {
                queue.queue_screenshot(request);
            }
            assert_eq!(queue.save_queued_screenshots(surface.as_ref()), expected);
            assert!(queue.is_empty());
            assert!(queue.save_queued_screenshots(surface.as_ref()).is_empty());
        }
    }

    /// RenderFrame (0x0052A600) skips SaveScreenshots during loading. Both the
    /// movie path (0x0052A76B) and EndFrame (0x00528F05) write the queue.
    #[test]
    fn render_frame_0x0052a600_only_loading_defers_screenshots() {
        for (world_off, movie, frame, save) in [
            (true, false, RenderFrame::LoadingGui, false),
            (true, true, RenderFrame::LoadingGui, false),
            (false, true, RenderFrame::Movie, true),
            (false, false, RenderFrame::EndFrame, true),
        ] {
            let actual = render_frame(world_off, movie);
            assert_eq!(actual, frame, "{world_off} {movie}");
            assert_eq!(actual.saves_screenshots(), save, "{frame:?}");
        }
    }

    /// BeginPillarbox (0x005273B0) truncates the width and halves the screen and
    /// box separately. This matters for a 1366-wide screen with a 1365-wide box.
    #[test]
    fn begin_pillarbox_0x005273b0_centres_wide_windows_only() {
        for (w, h, expected) in [
            (1920, 0, None),
            (1920, 1080, None),
            (2560, 1440, None),
            (1280, 720, None),
            (1920, 1200, None),
            (1024, 768, None),
            (1921, 1080, Some((0, 1920, 1080))),
            (2560, 1080, Some((320, 1920, 1080))),
            (1366, 768, Some((1, 1365, 768))),
            (3440, 1440, Some((440, 2560, 1440))),
            (2561, 1080, Some((320, 1920, 1080))),
        ] {
            assert_eq!(rectangle(w, h).map(|r| (r.x, r.width, r.height)), expected, "{w}x{h}");
        }
    }

    #[test]
    fn get_gamma_0x005ddb00_changes_slope_at_the_midpoint() {
        for (slider, gamma) in [
            (0.0, 0.5),
            (0.125, 0.625),
            (0.25, 0.75),
            (0.5, 1.0),
            (0.75, 2.0),
            (1.0, 3.0),
        ] {
            assert_eq!(gamma_of_slider(slider), gamma, "{slider}");
        }
        // Just under a half: 0.5 - 2^-24 (the float right under it, 0.5 - 2^-25, plus 0.5 rounds to 1 as a float, in
        // the exe's FSTP to float as here).
        let below = 0.5 - f32::EPSILON / 2.0;
        assert_eq!(gamma_of_slider(below), 1.0 - f32::EPSILON / 2.0);
        assert!(gamma_of_slider(0.49) < 1.0);
        let mut last = gamma_of_slider(0.0);
        for i in 1..=100 {
            let gamma = gamma_of_slider(i as f32 / 100.0);
            assert!(gamma > last, "slider {i}/100");
            last = gamma;
        }
    }
}
