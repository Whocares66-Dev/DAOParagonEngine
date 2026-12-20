//! Local Player Profile screenshots. The movie receives opaque image names, never document paths.

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
use paragon_core::app::screenshot::{USER_FOLDER, extract_maker_note, parse_maker_note, strip_nonstandard_exif};
use paragon_core::gui::panels::profile::Screenshot;
use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

// GUICommunityFeatures::ScreenshotFolderOf (0x00620940), RefreshData (0x00625830).
const FOLDERS: [&str; 3] = [USER_FOLDER[1], "Achievements", "Story"];

fn files(root: &Path, folder: &str) -> impl Iterator<Item = PathBuf> {
    let shots = root.join(USER_FOLDER[0]);
    let dir = shots.join(folder);
    let directory = |p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    (directory(&shots) && directory(&dir))
        .then(|| fs::read_dir(dir).ok())
        .flatten()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|item| item.file_type().is_ok_and(|ty| ty.is_file()))
        .map(|item| item.path())
        .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("jpg")))
}

fn image_name(path: &Path) -> String {
    static KEY: OnceLock<RandomState> = OnceLock::new();
    format!("shot-{:016x}.jpg", KEY.get_or_init(RandomState::new).hash_one(path))
}

pub(super) fn screenshots() -> Vec<Screenshot> {
    let Some(root) = paragon_assets::profile_folder() else {
        return vec![];
    };
    let mut shots = Vec::new();
    let mut header = Vec::new();
    for (category, folder) in (0..).zip(FOLDERS) {
        let mut paths: Vec<_> = files(&root, folder).collect();
        paths.sort();
        for path in paths {
            let Ok(file) = fs::File::open(&path) else { continue };
            header.clear();
            // One JPEG segment suffices for the game's metadata. Defer image decoding to loadMovie.
            if file.take(u64::from(u16::MAX)).read_to_end(&mut header).is_err() || !header.starts_with(b"\xff\xd8\xff")
            {
                continue;
            }
            let mut shot = Screenshot {
                filename: image_name(&path),
                display: true,
                category,
                ..Default::default()
            };
            if let Some(note) = extract_maker_note(&header) {
                let meta = parse_maker_note(note);
                shot.title = meta.title;
                shot.description = meta.description;
                shot.date = meta.date;
                shot.hero = meta.hero;
                shot.hero_class_id = meta.hero_class_id;
                shot.status = meta.status;
                shot.kind = meta.kind;
                shot.aspect = meta.aspect;
            }
            if shot.aspect == 0.0
                && let Some(aspect) = jpeg_aspect(&header)
            {
                // Ordinary JPEGs without a MakerNote (or without an Aspect field) fall back to frame dimensions.
                shot.aspect = aspect;
            }
            let note = path.with_added_extension("paragon.json");
            if fs::symlink_metadata(&note).is_ok_and(|m| m.is_file() && m.len() < 1024 * 1024)
                && let Ok(bytes) = fs::read(note)
                && let Ok([title, description]) = serde_json::from_slice::<[String; 2]>(&bytes)
            {
                shot.title = title;
                shot.description = description;
            }
            shots.push(shot);
        }
    }
    shots
}

// Find the baseline or progressive frame header without decoding the entire image.
fn jpeg_aspect(bytes: &[u8]) -> Option<f32> {
    let mut segments = bytes.strip_prefix(b"\xff\xd8")?;
    while let [0xff, marker, hi, lo, ..] = segments {
        let length = usize::from(u16::from_be_bytes([*hi, *lo]));
        if length < 2 || *marker == 0xda || *marker == 0xd9 {
            return None;
        }
        let segment = segments.get(4..2 + length)?;
        if matches!(*marker, 0xc0..=0xc2) {
            let [_, h1, h2, w1, w2, ..] = segment else { return None };
            let (width, height) = (u16::from_be_bytes([*w1, *w2]), u16::from_be_bytes([*h1, *h2]));
            return (width > 0 && height > 0).then(|| f32::from(width) / f32::from(height));
        }
        segments = &segments[2 + length..];
    }
    None
}

/// Movie-provided text is never used to form a filesystem path.
fn resolve(name: &str) -> Option<PathBuf> {
    let root = paragon_assets::profile_folder()?;
    FOLDERS
        .into_iter()
        .flat_map(|folder| files(&root, folder))
        .find(|p| image_name(p) == name)
}

/// Keep edits beside the picture. This works for ordinary JPEGs too and
/// preserves the original image and any existing EXIF data byte for byte.
pub(super) fn save(shot: &mut Screenshot) {
    if !shot.info_changed {
        return;
    }
    if let Some(path) = resolve(&shot.filename)
        && let Ok(json) = serde_json::to_string(&[&shot.title, &shot.description])
        && super::options::try_write_file(&path.with_added_extension("paragon.json"), &json).is_ok()
    {
        shot.info_changed = false;
    } else {
        bevy::log::warn!("Could not save screenshot notes");
    }
}

/// A confirmed deletion takes the image out of the gallery but leaves it
/// recoverable. Creating a fresh directory avoids overwriting a previous deletion.
pub(super) fn remove(name: &str) -> Option<()> {
    let path = resolve(name)?;
    let backup = path.with_file_name(format!(".deleted-{:016x}", RandomState::new().hash_one(&path)));
    fs::create_dir(&backup).ok()?;
    let dest = backup.join(path.file_name()?);
    fs::rename(&path, &dest).ok()?;
    let note = path.with_added_extension("paragon.json");
    if fs::symlink_metadata(&note).is_ok_and(|m| m.is_file()) {
        fs::rename(note, dest.with_added_extension("paragon.json")).ok()?;
    }
    Some(())
}

fn decode_picture_for_stage(
    mut bytes: Vec<u8>,
    request: &str,
) -> Option<(paragon_assets::atlas::Image, Option<(u32, u32)>)> {
    if !bytes.starts_with(b"\xff\xd8\xff") {
        return None;
    }
    strip_nonstandard_exif(&mut bytes);
    let image = Image::from_buffer(
        &bytes,
        ImageType::Extension("jpg"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::default(),
        RenderAssetUsages::default(),
    )
    .ok()?;
    let bitmap = paragon_assets::atlas::Image {
        width: image.width(),
        height: image.height(),
        rgba: image.data?,
    };
    let stage = paragon_assets::atlas::resolved_query_size(request, &bitmap)
        .filter(|&(w, h)| w > 0 && h > 0 && (w, h) != (bitmap.width, bitmap.height));
    Some((bitmap, stage))
}

/// Resolves a gallery screenshot at its full native resolution along with the requested Flash
/// logical stage size (`?Width=...&Height=...`), matching `Atlases::picture_for_stage` so the
/// caller wraps the native texels in a bilinear-smoothed SWF without CPU downscaling.
pub(super) fn picture_for_stage(request: &str) -> Option<(paragon_assets::atlas::Image, Option<(u32, u32)>)> {
    let name = request.split('?').next()?;
    let path = resolve(name)?;
    let bytes = fs::read(path).ok()?;
    decode_picture_for_stage(bytes, request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_screenshots_use_frame_dimensions() {
        let header = b"\xff\xd8\xff\xe0\x00\x04ab\xff\xc0\x00\x07\x08\x03\x00\x04\x00";
        assert_eq!(jpeg_aspect(header), Some(4. / 3.));
        assert_eq!(jpeg_aspect(&header[..header.len() - 1]), None);
        assert_eq!(jpeg_aspect(b"\xff\xd8\xff\xe1\x00\x00"), None);
    }

    #[test]
    fn native_note_has_utf16_fields_and_an_absolute_end() {
        let mut jpg = vec![0; 0x60];
        jpg[..4].copy_from_slice(b"\xff\xd8\xff\xe1");
        jpg[6..14].copy_from_slice(b"Exif\0\0II");
        jpg[0x32..0x46].copy_from_slice(b"Dragon Age: Origins\0");
        jpg[0x58..].copy_from_slice(b"UNICODE\0");
        jpg.extend(
            "Title^Héroïne~Aspect^1.5~Type^Story~"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        let end = u16::try_from(jpg.len()).unwrap();
        jpg[4..6].copy_from_slice(&end.to_be_bytes());
        assert!(extract_maker_note(&jpg[..jpg.len() - 1]).is_none());
        jpg.extend_from_slice(b"\xff\xe0");
        let meta = parse_maker_note(extract_maker_note(&jpg).unwrap());
        assert_eq!(meta.title, "Héroïne");
        assert_eq!(meta.kind, "Story");
        assert_eq!(meta.aspect, 1.5);
    }

    #[test]
    fn preview_keeps_native_resolution_and_reports_requested_stage_size() {
        let (w, h) = (320u32, 180u32);
        let rgb = vec![128u8; (w * h * 3) as usize];
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 90)
            .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        let meta = paragon_core::app::screenshot::ScreenshotMetadata {
            hero: "Warden".into(),
            kind: "User".into(),
            aspect: w as f32 / h as f32,
            ..Default::default()
        };
        let with_exif = paragon_core::app::screenshot::inject_exif(&jpg, &meta);

        let (bitmap, stage) =
            decode_picture_for_stage(with_exif, "shot-0123456789abcdef.jpg?Width=80&Height=45").unwrap();
        assert_eq!((bitmap.width, bitmap.height), (w, h));
        assert_eq!(stage, Some((80, 45)));
    }

    #[test]
    fn paths_stay_private_and_identical_filenames_in_different_folders_are_distinct() {
        let name = image_name(Path::new("User/example.jpg"));
        assert!(!name.contains("example"));
        assert_eq!(name, image_name(Path::new("User/example.jpg")));
        assert_ne!(name, image_name(Path::new("Story/example.jpg")));
    }

    #[cfg(unix)]
    #[test]
    fn gallery_skips_links_to_files_and_folders_outside_the_gallery() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("gallery-{:x}", RandomState::new().hash_one("test")));
        let shots = root.join(USER_FOLDER[0]);
        let user = shots.join(FOLDERS[0]);
        fs::create_dir_all(&user).unwrap();
        fs::write(root.join("other.jpg"), b"outside").unwrap();
        fs::write(user.join("regular.JPG"), b"inside").unwrap();
        symlink(root.join("other.jpg"), user.join("link.jpg")).unwrap();
        symlink(&root, shots.join(FOLDERS[1])).unwrap();
        assert_eq!(files(&root, FOLDERS[0]).collect::<Vec<_>>(), [user.join("regular.JPG")]);
        assert_eq!(files(&root, FOLDERS[1]).count(), 0);
        fs::remove_dir_all(root).unwrap();
    }
}
