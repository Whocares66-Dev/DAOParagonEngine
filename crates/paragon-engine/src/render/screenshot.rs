//! The screenshot key: `TakeScreenshotMessage` (bound to the Screenshot action, which `keymap.gda` gives Sysrq) names a
//! file in the documents' `Screenshots\User\` and queues the request, and the frame's end writes what was queued
//! (`paragon_core::app::screenshot`: `HandleMessage_TakeScreenshotMessage` 0x00642050,
//! `Renderer::SaveQueuedScreenshots` 0x0045A500). The window's picture is the frame as drawn, the interface over it; a
//! queue with a surface of its own (a renderer that draws to a texture, a portrait's) writes that texture instead,
//! through `Screenshot::image`.
//!
//! What the exe's handler also does is not here: the story and achievement folders (the message's text names them;
//! nothing in Paragon sends one), the file's embedded description (the hero, date, type and the like,
//! `JPGFileAccess::WriteExifIfAny`), and the crop of a request's rectangle (none is given).

use crate::input::KeyMessage;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use paragon_core::app::screenshot::{ImageFormat, LocalTime, Queue, Request, Save, render_frame, user_path};
use std::path::PathBuf;

/// Request to save a user screenshot, optionally suppressing `hide_in_screenshots: true` mod UI
/// movies (such as Photo Cam's control panel) for the captured frame.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenshotRequest {
    pub hide_mod_ui: bool,
}

#[derive(Resource, Default)]
struct CleanCaptureState {
    /// Screenshot paths waiting for one clean (panel-suppressed) frame to render before capturing.
    armed: Vec<PathBuf>,
    /// True after the clean capture frame was spawned, so `PreUpdate` restores mod UI visibility next frame.
    restore_next_frame: bool,
}

pub(crate) fn register(app: &mut App) {
    app.init_resource::<Screenshots>()
        .init_resource::<CleanCaptureState>()
        .add_message::<ScreenshotRequest>()
        .add_systems(
            PreUpdate,
            (restore_mod_ui, take).chain().after(crate::input::InputSet::Read),
        )
        .add_systems(
            Last,
            (queue_mod_screenshots, save_queued)
                .chain()
                .in_set(crate::frame::LastPhase::Screenshot),
        );
}

fn restore_mod_ui(mut clean: ResMut<CleanCaptureState>, scaleform: Option<Res<paragon_plugin::gui::ModScaleform>>) {
    if clean.restore_next_frame {
        clean.restore_next_frame = false;
        if let Some(sf) = scaleform {
            sf.set_screenshot_suppressed(false);
        }
    }
}

fn next_user_screenshot_path() -> Option<PathBuf> {
    let Some(documents) = documents() else {
        warn!("screenshot: no documents folder to write in");
        return None;
    };
    let path = user_path(&documents, &now(), 0);
    if let Some(folder) = path.parent()
        && let Err(e) = std::fs::create_dir_all(folder)
    {
        warn!("screenshot: {}: {e}", folder.display());
        return None;
    }
    Some(path)
}

fn queue_mod_screenshots(
    mut requests: MessageReader<ScreenshotRequest>,
    mut screenshots: ResMut<Screenshots>,
    mut clean: ResMut<CleanCaptureState>,
    scaleform: Option<Res<paragon_plugin::gui::ModScaleform>>,
) {
    // First, any clean capture armed on the previous frame has now rendered WITHOUT the suppressed panel:
    // queue it for immediate capture at the end of THIS frame, and schedule UI restore for next frame's PreUpdate.
    if !clean.armed.is_empty() {
        for path in clean.armed.drain(..) {
            screenshots.0.queue_screenshot(Request {
                path,
                format: ImageFormat::Jpg,
            });
        }
        clean.restore_next_frame = true;
    }

    for req in requests.read() {
        let Some(path) = next_user_screenshot_path() else {
            continue;
        };
        if req.hide_mod_ui {
            if let Some(sf) = &scaleform {
                sf.set_screenshot_suppressed(true);
            }
            clean.armed.push(path);
        } else {
            screenshots.0.queue_screenshot(Request {
                path,
                format: ImageFormat::Jpg,
            });
        }
    }
}

/// The main renderer's queue, which has no surface of its own: it writes the frame.
#[derive(Resource, Default)]
struct Screenshots(Queue);

/// The documents' `Dragon Age` folder, which the alias folders are under (PARAGON_DOCUMENTS names another).
fn documents() -> Option<PathBuf> {
    paragon_assets::profile_folder()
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
/// loading task draws writes none (`IGraphicsInternal::RenderFrame` 0x0052A600 returns before its `SaveScreenshots`):
/// the requests wait for the first frame with the world back on. A movie's frame writes them as any other.
fn save_queued(
    mut commands: Commands,
    mut screenshots: ResMut<Screenshots>,
    load: Option<Res<crate::ui::loadscreen::LoadScreen>>,
    movies: Option<Res<crate::ui::video::Movies>>,
    swapped: Option<Res<crate::world::transition::WorldSwappedThisFrame>>,
) {
    if swapped.is_some_and(|s| s.0) {
        return;
    }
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
