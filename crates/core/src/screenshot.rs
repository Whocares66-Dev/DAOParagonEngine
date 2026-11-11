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
