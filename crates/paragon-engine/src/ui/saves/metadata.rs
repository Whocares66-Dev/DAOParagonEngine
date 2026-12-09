//! Paragon save sidecars and screenshots.

use bevy::prelude::*;
use paragon_core::game::abilities::gate::CURRENT_CLASS;
use paragon_core::game::creature_update::LEVEL;
use paragon_core::gui::hero_stats::BACKGROUND;
use paragon_core::world::properties::PropertyValue;
use paragon_core::world::state::{object::Object, object_table::Objects};
use paragon_core::world::{ActiveHero, ActiveModule};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What an own save's list entry shows, beside its file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OwnMeta {
    pub name: String,
    pub hero: String,
    pub area: String,
    pub seconds: i32,
    /// When it was written, seconds since the epoch.
    pub saved_at: u64,
    pub class_id: i32,
    pub level: i32,
    /// The hero's race, gender and background, as the `.das.met` keeps them for the hero list (16805, 16804, 16806).
    #[serde(default)]
    pub race: i32,
    #[serde(default)]
    pub gender: i32,
    #[serde(default)]
    pub background: i32,
}

pub(super) fn meta_path(stem: &str) -> PathBuf {
    crate::save::capture::saves_dir().join(format!("{stem}.meta.json"))
}

/// The stem of an own save's file by its name, cleaned as `capture::save_file` cleans it: the sidecar and the picture
/// sit beside the file under the same stem.
fn file_stem(name: &str) -> String {
    crate::save::capture::save_file(name)
        .file_stem()
        .map_or_else(|| name.to_owned(), |s| s.to_string_lossy().into_owned())
}

/// The picture of an own save, beside it.
pub fn picture_path(stem: &str) -> PathBuf {
    crate::save::capture::saves_dir().join(format!("{stem}.dds"))
}

/// The creature's name as typed, which a save's sidecar keeps and the engine's folder name is made from.
pub(super) fn hero_raw_name(w: &paragon_core::world::World) -> String {
    raw_name(w.get(w.hero()))
}

fn raw_name(hero: Option<&Object>) -> String {
    hero.map_or_default(|h| h.name.text.clone().unwrap_or_else(|| h.tag.clone()))
}

/// An own save's sidecar written, for the save named `name` (the file's stem as `capture::save_file` makes it): what
/// the load list shows of it, as the engine's `.das.met` holds it (0x00648110: the character 16807, the save's name
/// 16808, the area 16800, the time played, the level and the class; the race 16805 by `GetRacialType`, the gender 16804
/// by the appearance's, the background 16806 by property 37, 0x0071AFB0), the area's name being the one the screens
/// show.
pub fn write_meta(world: &World, name: &str, save_name: String) {
    let (Some(hero), Some(table), Some(_)) = (
        world.get_resource::<ActiveHero>(),
        world.get_resource::<Objects>(),
        world.get_resource::<ActiveModule>(),
    ) else {
        return;
    };
    let entity = table.entity(hero.0);
    let creature = entity.and_then(|entity| world.get::<paragon_core::game::combat::CreatureData>(entity));
    let object = entity.and_then(|entity| world.get::<Object>(entity));
    let w = paragon_core::world::World::from_ecs(world);
    let h = hero.0;
    let area = world
        .get_resource::<crate::ui::gui::SharedTree>()
        .map_or_default(|t| t.0.lock().unwrap().area.clone());
    let meta = OwnMeta {
        name: save_name,
        hero: raw_name(object),
        area,
        seconds: w.play_time() as i32,
        saved_at: unix_of(std::time::SystemTime::now()),
        class_id: w.property(h, CURRENT_CLASS, PropertyValue::Total) as i32,
        level: w.property(h, LEVEL, PropertyValue::Total) as i32,
        race: creature.map_or(0, |o| o.identity.race),
        gender: paragon_core::world::creature::appearance::gender(creature),
        background: w.property(h, BACKGROUND, PropertyValue::Total) as i32,
    };
    if let Ok(json) = serde_json::to_vec(&meta) {
        let _ = std::fs::write(meta_path(&file_stem(name)), json);
    }
}

/// The world's picture without the interface, put into `into` when it comes (a save's, saving.rs:
/// [`crate::ui::picture`]).
pub fn shot_into(world: &World, into: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>) {
    if let Some(picture) = world.get_resource::<crate::ui::picture::Picture>() {
        picture.ask(into);
    }
}

/// The picture of an own save named `name`, written beside it after the save (the engine asks for the slot's
/// `screen.dds` right after `SaveGame::Write`, DAOLib dev/SAVES.md "A quicksave"): the old one removed, the new one
/// written where there is one.
pub fn write_picture(name: &str, picture: Option<Vec<u8>>) {
    write_picture_to(&picture_path(&file_stem(name)), picture);
}

/// A save's picture put at `path`: the old one removed, the new one written where there is one.
pub fn write_picture_to(path: &std::path::Path, picture: Option<Vec<u8>>) {
    let _ = std::fs::remove_file(path);
    if let Some(dds) = picture {
        let _ = std::fs::write(path, dds);
    }
}

/// An uncompressed 32-bit DDS of a picture, 320 wide (the size the screens show it at is about that).
pub(crate) fn dds_of(image: &Image) -> Option<Vec<u8>> {
    let rgba = image.clone().try_into_dynamic().ok()?.to_rgba8();
    let (sw, sh) = (rgba.width() as usize, rgba.height() as usize);
    if sw == 0 || sh == 0 {
        return None;
    }
    let (w, h) = (320usize, (320 * sh / sw).max(1));
    let src = rgba.as_raw();
    let mut out = Vec::with_capacity(128 + w * h * 4);
    out.extend_from_slice(b"DDS ");
    let mut header = [0u32; 31];
    header[0] = 124;
    header[1] = 0x1007 | 0x8;
    header[2] = h as u32;
    header[3] = w as u32;
    header[4] = (w * 4) as u32;
    // The pixel format (offset 76): 32 bits, red 0x00FF0000, green 0xFF00, blue 0xFF, alpha 0xFF000000.
    header[18] = 32;
    header[19] = 0x41;
    header[21] = 32;
    header[22] = 0x00FF_0000;
    header[23] = 0x0000_FF00;
    header[24] = 0x0000_00FF;
    header[25] = 0xFF00_0000;
    header[26] = 0x1000;
    for v in header {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for y in 0..h {
        for x in 0..w {
            let o = ((y * sh / h) * sw + x * sw / w) * 4;
            out.extend_from_slice(&[src[o + 2], src[o + 1], src[o], 255]);
        }
    }
    Some(out)
}

/// A time as seconds since the epoch (0 for one before it).
pub(super) fn unix_of(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
