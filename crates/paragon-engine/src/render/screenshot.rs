//! The screenshot key: `TakeScreenshotMessage` (bound to the Screenshot action, which `keymap.gda` gives Sysrq) names a
//! file in the documents' `Screenshots\User\` and queues the request, and the frame's end writes what was queued
//! (`paragon_core::app::screenshot`: `HandleMessage_TakeScreenshotMessage` 0x00642050,
//! `Renderer::SaveQueuedScreenshots` 0x0045A500). The window's picture is the final presented frame (including any
//! MetalFX/FSR3 upscaling and HUD); a queue with a surface of its own writes that texture instead, through
//! `Screenshot::image`. User JPEGs embed Dragon Age: Origins EXIF MakerNote metadata (`JPGFileAccess::WriteExif`
//! 0x004E2D30: Hero, HeroClassID, Date, Type, Status, Aspect).
//!
//! What the exe's handler also does is not here: the story and achievement folders (the message's text names them;
//! nothing in Paragon sends one), and the crop of a request's rectangle (none is given).

use crate::input::KeyMessage;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use paragon_core::app::screenshot::{
    ImageFormat, LocalTime, Queue, Request, Save, ScreenshotMetadata, inject_exif, render_frame, user_path,
};
use std::path::PathBuf;

const USER_SCREENSHOT_JPEG_QUALITY: u8 = 95;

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

/// Shared per-frame capture readiness computed once in `LastPhase::Screenshot` for both
/// user screenshots (`render::screenshot`) and save thumbnails (`ui::picture`).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FrameCaptureReadiness {
    /// Whether a user screenshot (PrintScreen / Photo Cam) can be taken on this frame:
    /// allowed when the world is visible or a Bink movie is playing, and not on a level-swap frame.
    pub(crate) user_screenshot_allowed: bool,
    /// Whether the 3D world scene is settled, compiled, and visible for a clean `screen.dds` save thumbnail.
    pub(crate) world_settled: bool,
}

impl Default for FrameCaptureReadiness {
    fn default() -> Self {
        Self {
            user_screenshot_allowed: true,
            world_settled: true,
        }
    }
}

/// Evaluates [`FrameCaptureReadiness`] from the shared load, movie, asset, and pipeline state.
#[expect(clippy::too_many_arguments, reason = "Bevy system parameters")]
pub(crate) fn sync_frame_capture_readiness(
    mut readiness: ResMut<FrameCaptureReadiness>,
    load: Option<Res<crate::ui::loadscreen::LoadScreen>>,
    compiling: Option<Res<crate::ui::loadscreen::Compiling>>,
    pending_assets: Option<Res<crate::world::level::pending::PendingAssets>>,
    movies: Option<Res<crate::ui::video::Movies>>,
    swapped: Option<Res<crate::world::transition::WorldSwappedThisFrame>>,
    roots: Query<(), With<crate::world::level::LevelRoot>>,
    meshes: Query<(), With<Mesh3d>>,
) {
    let swapped = swapped.is_some_and(|s| s.0);
    let world_hidden = load
        .as_deref()
        .is_some_and(crate::ui::loadscreen::LoadScreen::world_hidden);
    let loading = load
        .as_deref()
        .is_some_and(crate::ui::loadscreen::LoadScreen::loading_in_progress);
    let movie_playing = movies.as_deref().is_some_and(crate::ui::video::Movies::playing);
    let frame = render_frame(world_hidden, movie_playing);
    let level_present = load.is_none() || (!roots.is_empty() && !meshes.is_empty());

    readiness.user_screenshot_allowed = !swapped && frame.saves_screenshots();
    readiness.world_settled = !swapped
        && frame.saves_screenshots()
        && !movie_playing
        && !loading
        && level_present
        && pending_assets.is_none_or(|p| p.is_empty())
        && compiling.is_none_or(|c| !c.is_compiling());
}

pub(crate) fn register(app: &mut App) {
    app.init_resource::<Screenshots>()
        .init_resource::<CleanCaptureState>()
        .init_resource::<FrameCaptureReadiness>()
        .add_message::<ScreenshotRequest>()
        .add_systems(
            PreUpdate,
            (restore_mod_ui, take).chain().after(crate::input::InputSet::Read),
        )
        .add_systems(
            Last,
            (sync_frame_capture_readiness, queue_mod_screenshots, save_queued)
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
        // The key's message names no story event (0x0064244A tests the id, which is 0).
        let Some(path) = next_user_screenshot_path() else {
            continue;
        };
        screenshots.0.queue_screenshot(Request {
            path,
            format: ImageFormat::Jpg,
        });
    }
}

/// Captures `GameModeController::HandleMessage_TakeScreenshotMessage` (0x00642050) metadata:
/// hero display name (fallback `"---"`), hero class id, localized date, type (`0x615f4`), and
/// offline status (`0x5d925`). `aspect` is filled from the actual captured pixel dimensions.
fn snapshot_metadata(world: &World) -> ScreenshotMetadata {
    let install = world.get_resource::<crate::world::level::Install>();
    let talks = world.get_resource::<crate::conversation::dialogue::talks::Talks>();

    let mut hero = "---".to_owned();
    let mut hero_class_id = String::new();
    if crate::scripting::rules::has_rules(world) {
        let w = crate::scripting::rules::rules(world);
        let hero_id = w.hero();
        if let Some(obj) = w.get(hero_id)
            && w.creature(hero_id).is_some()
        {
            let resolved_name = obj
                .name
                .text
                .clone()
                .or_else(|| {
                    obj.name
                        .strref
                        .and_then(|id| u32::try_from(id).ok())
                        .and_then(|id| talks.and_then(|t| t.string(id)))
                })
                .filter(|s| !s.is_empty());
            if let Some(name) = resolved_name {
                hero = name;
            }
            let class = w.property(
                hero_id,
                paragon_core::game::abilities::gate::CURRENT_CLASS,
                paragon_core::world::properties::PropertyValue::Total,
            ) as i32;
            if class > 0 {
                hero_class_id = class.to_string();
            }
        }
    }

    let local = chrono::Local::now();
    let date = match (install, talks) {
        (Some(install), Some(talks)) => {
            use chrono::Datelike;
            let locale = paragon_assets::language().to_ascii_lowercase();
            let (dates, pattern, _) = paragon_data::save::datetime::content_formats(&install.0, talks, &locale);
            dates.apply_date_time_format(
                &pattern,
                paragon_core::gui::panels::datetime::Parts {
                    year: local.year(),
                    month: local.month(),
                    day: local.day(),
                    hour: 0,
                    minute: 0,
                },
            )
        }
        _ => local.format("%Y-%m-%d").to_string(),
    };

    let kind = talks
        .and_then(|t| t.string(0x615f4))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "User".to_owned());
    let status = talks
        .and_then(|t| t.string(0x5d925))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Offline".to_owned());

    ScreenshotMetadata {
        date,
        hero,
        hero_class_id,
        status,
        kind,
        ..Default::default()
    }
}

fn linear_to_srgb_u8(c: f32) -> u8 {
    let c = if c.is_finite() { c.clamp(0.0, 1.0) } else { 0.0 };
    let srgb = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// Converts a captured swapchain `Image` at full native resolution to tightly-packed RGB8.
/// Handles linear extended-sRGB `Rgba16Float` HDR drawables by normalizing against
/// `sdr_reference_white` and applying the sRGB OETF so HDR screenshots match display brightness.
fn captured_image_to_rgb8(image: &Image, sdr_reference_white: f32) -> Option<(u32, u32, Vec<u8>)> {
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return None;
    }
    if image.texture_descriptor.format == TextureFormat::Rgba16Float {
        let data = image.data.as_ref()?;
        let pixel_count = (width as usize).checked_mul(height as usize)?;
        if data.len() < pixel_count * 8 {
            return None;
        }
        let inv_white = if sdr_reference_white.is_finite() && sdr_reference_white > 0.0 {
            1.0 / sdr_reference_white
        } else {
            1.0
        };
        let mut rgb = Vec::with_capacity(pixel_count * 3);
        for px in data[..pixel_count * 8].as_chunks::<8>().0 {
            let r = half::f16::from_le_bytes([px[0], px[1]]).to_f32() * inv_white;
            let g = half::f16::from_le_bytes([px[2], px[3]]).to_f32() * inv_white;
            let b = half::f16::from_le_bytes([px[4], px[5]]).to_f32() * inv_white;
            rgb.push(linear_to_srgb_u8(r));
            rgb.push(linear_to_srgb_u8(g));
            rgb.push(linear_to_srgb_u8(b));
        }
        return Some((width, height, rgb));
    }
    let rgb = image.clone().try_into_dynamic().ok()?.to_rgb8();
    Some((rgb.width(), rgb.height(), rgb.into_raw()))
}

fn encode_user_screenshot_jpeg(
    width: u32,
    height: u32,
    rgb: &[u8],
    meta: &ScreenshotMetadata,
) -> Result<Vec<u8>, String> {
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, USER_SCREENSHOT_JPEG_QUALITY)
        .encode(rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(inject_exif(&jpg, meta))
}

fn save_user_screenshot(
    path: PathBuf,
    meta: ScreenshotMetadata,
    sdr_reference_white: f32,
) -> impl FnMut(On<ScreenshotCaptured>) {
    move |captured: On<ScreenshotCaptured>| {
        let Some((width, height, rgb)) = captured_image_to_rgb8(&captured.image, sdr_reference_white) else {
            warn!(
                "screenshot: failed to convert {:?} image for {}",
                captured.image.texture_descriptor.format,
                path.display()
            );
            return;
        };
        let mut meta = meta.clone();
        meta.aspect = width as f32 / height as f32;
        match encode_user_screenshot_jpeg(width, height, &rgb, &meta) {
            Ok(bytes) => {
                if let Err(e) = std::fs::write(&path, bytes) {
                    warn!("screenshot: failed to write {}: {e}", path.display());
                }
            }
            Err(e) => warn!("screenshot: failed to encode {}: {e}", path.display()),
        }
    }
}

/// `SaveQueuedScreenshots` after the frame: each queued request written, in order, and the queue emptied. A frame the
/// loading task draws writes none (`IGraphicsInternal::RenderFrame` 0x0052A600 returns before its `SaveScreenshots`):
/// the requests wait for the first frame with the world back on. A movie's frame writes them as any other.
fn save_queued(world: &mut World) {
    if !world.resource::<FrameCaptureReadiness>().user_screenshot_allowed {
        return;
    }
    let queued = world
        .resource_mut::<Screenshots>()
        .0
        .save_queued_screenshots::<Handle<Image>>(None);
    if queued.is_empty() {
        return;
    }
    let meta = snapshot_metadata(world);
    let sdr_reference_white = world
        .get_resource::<crate::render::hdr_output::HdrOutputState>()
        .map_or(1.0, |hdr| hdr.sdr_reference_white());
    for save in queued {
        match save {
            Save::Frame(request) => {
                info!("screenshot: {}", request.path.display());
                if request.format == ImageFormat::Jpg {
                    world.spawn(Screenshot::primary_window()).observe(save_user_screenshot(
                        request.path,
                        meta.clone(),
                        sdr_reference_white,
                    ));
                } else {
                    world
                        .spawn(Screenshot::primary_window())
                        .observe(save_to_disk(request.path));
                }
            }
            Save::Surface(surface, request) => {
                info!("screenshot of a surface: {}", request.path.display());
                world
                    .spawn(Screenshot::image(surface))
                    .observe(save_to_disk(request.path));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
    use bevy::render::render_resource::{Extent3d, TextureDimension};
    use paragon_core::app::screenshot::{extract_maker_note, parse_maker_note};

    #[test]
    fn hdr_rgba16f_capture_normalizes_white_and_applies_srgb_oetf() {
        let half_bytes = |v: f32| half::f16::from_f32(v).to_le_bytes();
        // Two pixels with sdr_reference_white = 2.0:
        // Pixel 0: linear 0.21404 * 2.0 (mid-gray -> sRGB ~128), 0.0, 2.0 (diffuse white -> sRGB 255).
        // Pixel 1: HDR highlight 4.0 (> white -> clamps to 255), NaN (-> 0), negative (-> 0).
        let mut raw = Vec::new();
        for v in [0.214_04 * 2.0, 0.0, 2.0, 1.0, 4.0, f32::NAN, -0.5, 1.0] {
            raw.extend_from_slice(&half_bytes(v));
        }
        let img = Image::new(
            Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            raw,
            TextureFormat::Rgba16Float,
            RenderAssetUsages::MAIN_WORLD,
        );
        let (w, h, rgb) = captured_image_to_rgb8(&img, 2.0).expect("hdr capture converts");
        assert_eq!((w, h), (2, 1));
        assert!(
            (i16::from(rgb[0]) - 128).abs() <= 1,
            "expected mid-gray ~128, got {}",
            rgb[0]
        );
        assert_eq!(rgb[1], 0);
        assert_eq!(rgb[2], 255);
        assert_eq!(&rgb[3..6], &[255, 0, 0]);
    }

    #[test]
    fn user_screenshot_jpeg_preserves_full_resolution_and_roundtrips_metadata() {
        let (w, h) = (320u32, 200u32);
        let rgb: Vec<u8> = (0..(w * h * 3) as usize).map(|i| (i % 251) as u8).collect();
        let meta = ScreenshotMetadata {
            date: "12/20/2026".into(),
            hero: "Cousland".into(),
            hero_class_id: "1".into(),
            status: "Offline".into(),
            kind: "User".into(),
            aspect: w as f32 / h as f32,
            ..Default::default()
        };
        let bytes = encode_user_screenshot_jpeg(w, h, &rgb, &meta).expect("encode jpeg");

        // Decodes directly with standard JPEG decoder (no EXIF stripping needed) at full native size.
        let decoded = Image::from_buffer(
            &bytes,
            ImageType::Extension("jpg"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::default(),
            RenderAssetUsages::default(),
        )
        .expect("standard jpeg decoder accepts injected exif");
        assert_eq!((decoded.width(), decoded.height()), (w, h));

        // Embedded MakerNote round-trips all fields.
        let parsed = parse_maker_note(extract_maker_note(&bytes).expect("exif present"));
        assert_eq!(parsed.hero, "Cousland");
        assert_eq!(parsed.hero_class_id, "1");
        assert_eq!(parsed.date, "12/20/2026");
        assert_eq!(parsed.kind, "User");
        assert_eq!(parsed.status, "Offline");
        assert!((parsed.aspect - 1.6).abs() < 1e-5);
    }
}
