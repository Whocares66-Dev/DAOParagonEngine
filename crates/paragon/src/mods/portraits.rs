//! Bridges [`ModPortraits`] with Paragon's portrait studio so mods can display live rendered
//! portraits (both square and circularly alpha-masked) for ANY creature in the world.

use std::collections::HashMap;

use bevy::prelude::*;
use paragon_plugin::ui::{ModPortraits, mask_circle_rgba, rgba_image};

use crate::world::level::Install;

/// Copies finished studio portraits (and static `.dds` portrait overrides) into Bevy `Image`
/// handles stored in [`ModPortraits`].
#[cfg(feature = "gui")]
pub(super) fn sync_mod_portraits(
    mut mod_portraits: ResMut<ModPortraits>,
    names: Option<Res<crate::ui::portrait::PortraitNames>>,
    registered: Option<Res<crate::ui::portrait::Registered>>,
    install: Option<Res<Install>>,
    mut images: ResMut<Assets<Image>>,
    mut cached_tokens: Local<HashMap<u32, String>>,
) {
    let (Some(names), Some(registered)) = (names, registered) else {
        return;
    };
    let wanted: Vec<u32> = mod_portraits.pending().collect();
    if wanted.is_empty() {
        return;
    }

    let reg_guard = registered.0.lock().unwrap();
    for id in wanted {
        let Some(token) = names.0.get(&id) else {
            continue;
        };
        if cached_tokens.get(&id).is_some_and(|prev| prev == token) && mod_portraits.image(id).is_some() {
            continue;
        }
        let picture = reg_guard.get(token).cloned().or_else(|| {
            let install = install.as_deref()?;
            let bytes = install
                .0
                .read(&format!("{token}.dds"))
                .or_else(|_| install.0.read(token))
                .ok()?;
            paragon_gui::atlas::decode_dds(&bytes)
        });
        let Some(pic) = picture else {
            continue;
        };
        if pic.width == 0 || pic.height == 0 || pic.rgba.len() != (pic.width * pic.height * 4) as usize {
            continue;
        }
        let circle_rgba = mask_circle_rgba(pic.width, pic.height, &pic.rgba, 0.84);
        let square = images.add(rgba_image(pic.width, pic.height, pic.rgba));
        let circular = images.add(rgba_image(pic.width, pic.height, circle_rgba));
        mod_portraits.insert_pair(id, square, circular);
        cached_tokens.insert(id, token.clone());
    }
}

/// No-op fallback when built without the `gui` feature.
#[cfg(not(feature = "gui"))]
pub(super) fn sync_mod_portraits(_mod_portraits: ResMut<ModPortraits>) {}
