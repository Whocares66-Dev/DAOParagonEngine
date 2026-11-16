//! The screenshot key: `TakeScreenshotMessage` (bound to the Screenshot action, which `keymap.gda` gives Sysrq) names a file in the
//! documents' `Screenshots\User\` and queues the request, and the frame's end writes what was queued
//! (`paragon_core::rendering::screenshot`: `HandleMessage_TakeScreenshotMessage` 0x00642050, `Renderer::SaveQueuedScreenshots` 0x0045A500).
//! The window's picture is the frame as drawn, the interface over it; a queue with a surface of its own (a renderer that draws to a
//! texture, a portrait's) writes that texture instead, through `Screenshot::image`.
//!
//! What the exe's handler also does is not here: the story and achievement folders (the message's text names them; nothing in
//! Paragon sends one), the file's embedded description (the hero, date, type and the like, `JPGFileAccess::WriteExifIfAny`), and
//! the crop of a request's rectangle (none is given).

use crate::input::KeyMessage;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use paragon_core::rendering::screenshot::{ImageFormat, LocalTime, Queue, Request, Save, render_frame, user_path};
use std::path::PathBuf;

pub struct ScreenshotPlugin;

impl Plugin for ScreenshotPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Screenshots>()
            .add_systems(PreUpdate, take.after(crate::input::InputSet::Read))
            .add_systems(Last, save_queued);
    }
}

/// The main renderer's queue, which has no surface of its own: it writes the frame.
#[derive(Resource, Default)]
struct Screenshots(Queue);

/// The documents' `Dragon Age` folder, which the alias folders are under (PARAGON_DOCUMENTS names another).
fn documents() -> Option<PathBuf> {
    daolib_sys::profile_folder()
}

fn now() -> LocalTime {
    use chrono::{Datelike, Timelike};
    let now = chrono::Local::now();
    // The calendar's fields are small, so each fits the 16 bits `SYSTEMTIME` gives (0x00642424).
    let field = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
    LocalTime {
        year: u16::try_from(now.year()).unwrap_or(u16::MAX),
        month: field(now.month()),
        day: field(now.day()),
        hour: field(now.hour()),
        minute: field(now.minute()),
        second: field(now.second()),
        millisecond: field(now.timestamp_subsec_millis()),
    }
}

/// `TakeScreenshotMessage` from the key: the folder made where it is not there (0x006422BB), the request queued
/// (`RequestScreenshot` 0x00527F90 to `QueueScreenshot` 0x0045A4F0).
fn take(mut messages: MessageReader<KeyMessage>, mut screenshots: ResMut<Screenshots>) {
    for m in messages.read() {
        if *m != KeyMessage::TakeScreenshot {
            continue;
        }
        let Some(documents) = documents() else {
            warn!("screenshot: no documents folder to write in");
            continue;
        };
        // The key's message names no story event (0x0064244A tests the id, which is 0).
        let path = user_path(&documents, &now(), 0);
        if let Some(folder) = path.parent()
            && let Err(e) = std::fs::create_dir_all(folder)
        {
            warn!("screenshot: {}: {e}", folder.display());
            continue;
        }
        screenshots.0.queue_screenshot(Request {
            path,
            format: ImageFormat::Jpg,
        });
    }
}

/// `SaveQueuedScreenshots` after the frame: each queued request written, in order, and the queue emptied. A frame the
/// loading task draws writes none (`IGraphicsInternal::RenderFrame` 0x0052A600 returns before its `SaveScreenshots`): the
/// requests wait for the first frame with the world back on. A movie's frame writes them as any other.
fn save_queued(
    mut commands: Commands,
    mut screenshots: ResMut<Screenshots>,
    load: Option<Res<crate::ui::loadscreen::LoadScreen>>,
    movies: Option<Res<crate::ui::video::Movies>>,
) {
    let frame = render_frame(
        load.is_some_and(|l| l.world_hidden()),
        movies.is_some_and(|m| m.playing()),
    );
    if !frame.saves_screenshots() {
        return;
    }
    for save in screenshots.0.save_queued_screenshots::<Handle<Image>>(None) {
        match save {
            Save::Frame(request) => {
                info!("screenshot: {}", request.path.display());
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(request.path));
            }
            Save::Surface(surface, request) => {
                info!("screenshot of a surface: {}", request.path.display());
                commands
                    .spawn(Screenshot::image(surface))
                    .observe(save_to_disk(request.path));
            }
        }
    }
}
