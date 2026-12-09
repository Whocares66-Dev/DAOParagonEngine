//! Loads authentic Dragon Age: Origins UI atlas sprites (`atl_shared_*`) and serif fonts
//! (`nogard.ttf`, `nogard_text.ttf`) on demand into [`ModUiArt`] for native Bevy mod UI.

use bevy::prelude::*;
use paragon_plugin::ui::{ModUiArt, SpritePixels, rgba_image};

use crate::world::level::Install;

/// Extracts requested DAO UI atlas sprites and game fonts into [`ModUiArt`].
#[cfg(feature = "gui")]
pub(super) fn sync_mod_ui_art(
    install: Option<Res<Install>>,
    mut ui_art: ResMut<ModUiArt>,
    mut images: ResMut<Assets<Image>>,
    mut fonts: ResMut<Assets<Font>>,
    mut atlas: Local<Option<paragon_gui::atlas::Atlases>>,
    mut fonts_checked: Local<bool>,
) {
    let Some(install) = install else {
        return;
    };

    if !*fonts_checked {
        *fonts_checked = true;
        let heading = install
            .0
            .read("nogard.ttf")
            .ok()
            .map(|bytes| fonts.add(Font::from_bytes(bytes)));
        let body = install
            .0
            .read("nogard_text.ttf")
            .ok()
            .map(|bytes| fonts.add(Font::from_bytes(bytes)));
        ui_art.set_fonts(heading, body);
    }

    let pending = ui_art.pending_sprites();
    if pending.is_empty() {
        return;
    }

    let atlas = atlas.get_or_insert_with(|| paragon_gui::atlas::Atlases::new(install.0.clone()));
    for name in pending {
        if let Some(pic) = atlas.picture(&name)
            && pic.width > 0
            && pic.height > 0
            && pic.rgba.len() == (pic.width * pic.height * 4) as usize
        {
            let handle = images.add(rgba_image(pic.width, pic.height, pic.rgba.clone()));
            ui_art.insert_sprite(
                name,
                handle,
                SpritePixels {
                    width: pic.width,
                    height: pic.height,
                    rgba: pic.rgba,
                },
            );
            continue;
        }
        // Fallback: load standalone `.dds` icon textures from the game install (e.g. `classico_mage`).
        let dds_file = if name.ends_with(".dds") {
            name.clone()
        } else {
            format!("{name}.dds")
        };
        if let Ok(img) = crate::world::level::pictures::read_image(&install.0, &dds_file, true) {
            let w = img.width();
            let h = img.height();
            let handle = images.add(img);
            ui_art.insert_sprite(
                name,
                handle,
                SpritePixels {
                    width: w,
                    height: h,
                    rgba: Vec::new(),
                },
            );
        } else {
            ui_art.mark_missing(&name);
        }
    }
}

/// Fallback when built without the `gui` feature.
#[cfg(not(feature = "gui"))]
pub(super) fn sync_mod_ui_art(
    install: Option<Res<Install>>,
    mut ui_art: ResMut<ModUiArt>,
    mut fonts: ResMut<Assets<Font>>,
    mut fonts_checked: Local<bool>,
) {
    let Some(install) = install else {
        return;
    };
    if !*fonts_checked {
        *fonts_checked = true;
        let heading = install
            .0
            .read("nogard.ttf")
            .ok()
            .map(|bytes| fonts.add(Font::from_bytes(bytes)));
        let body = install
            .0
            .read("nogard_text.ttf")
            .ok()
            .map(|bytes| fonts.add(Font::from_bytes(bytes)));
        ui_art.set_fonts(heading, body);
    }
}
