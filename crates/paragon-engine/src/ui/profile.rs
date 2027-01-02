//! GUICommunityFeatures::OnShow (0x00625390). Local profile only.
use super::gui::{SharedTree, dispatch::Cx};
use super::profile_gallery as gallery;
use paragon_core::gui::panels::{
    popup::{PopupData, show_popup_layer},
    profile::Profile,
};

const FILTER: &str = "OnlineOptions.ScreenshotFilterOption";

pub(super) fn show(cx: &mut Cx) {
    let mut profile = Profile {
        achievements: super::profile_achievements::achievements(cx.install, cx.talks, cx.world.interface()),
        screenshots: super::profile_gallery::screenshots(),
        filters: std::array::from_fn(|i| cx.talks.string(0x61399 + i as u32).unwrap_or_default()),
        online_details: cx.talks.string(0x610a9).unwrap_or_default(),
        ..Default::default()
    };
    let mut tree = cx.tree.lock();
    profile.filter(tree.options.number(FILTER) as usize);
    tree.profile = Some(profile);
}

pub(super) fn close(tree: &SharedTree) {
    if let Some(mut profile) = tree.lock().profile.take() {
        profile.screenshots.iter_mut().for_each(gallery::save);
    }
}

pub(super) fn message(message: &str, cx: &mut Cx) -> bool {
    let Some(command) = message.strip_prefix("GUICommunityFeatures.") else {
        return false;
    };
    let mut tree = cx.tree.lock();
    let filter = tree.options.number(FILTER) as usize;
    let Some(profile) = tree.profile.as_mut() else {
        return false;
    };
    let text = |id| cx.talks.string(id).unwrap_or_default();
    match command {
        "UploadSelectedScreenshots" | "DeleteSelectedScreenshots" => {
            let mut popup = PopupData::default();
            let delete = command == "DeleteSelectedScreenshots";
            profile.pending_delete.clear();
            if delete {
                profile.pending_delete.extend(
                    profile
                        .screenshots
                        .iter()
                        .filter(|s| s.selected)
                        .map(|s| s.filename.clone()),
                );
            }
            if profile.pending_delete.is_empty() {
                popup.message = text(if delete { 0x5cf9e } else { 0x5cf9d });
                popup.labels[0] = text(0x4f76b);
                popup.callbacks[0] = "GUI.DialogBoxClosed".into();
            } else {
                popup.message = text(0x5cf9f);
                popup.labels[0] = text(0x4f770);
                popup.labels[1] = text(0x4f771);
                popup.callbacks[0] = "GUICommunityFeatures.GUICanDeleteSS 1".into();
                popup.callbacks[1] = "GUICommunityFeatures.GUICanDeleteSS 0".into();
            }
            show_popup_layer(&mut tree.popup_layer, &popup);
            tree.handle_message_show_dialog_box_message();
        }
        "GUICanDeleteSS 0" | "GUICanDeleteSS 1" => {
            let pending = std::mem::take(&mut profile.pending_delete);
            if pending.is_empty() {
                return false;
            }
            if command.ends_with('1') {
                profile.screenshots.iter_mut().for_each(gallery::save);
                for filename in pending {
                    if gallery::remove(&filename).is_none() {
                        bevy::log::warn!("Could not move screenshot and notes out of the gallery");
                    }
                }
                profile.screenshots = gallery::screenshots();
                profile.filter(filter);
            }
            tree.handle_message_dialog_box_closed_message(cx.world);
        }
        _ => {
            if let Some(i) = command.strip_prefix("ScreenshotInfoChanged ") {
                if let Ok(i) = i.parse::<usize>()
                    && let Some(shot) = profile.screenshots.get_mut(i)
                {
                    gallery::save(shot);
                }
                return true;
            }
            if let Some(index) = command.strip_prefix("ClearAchievementStatus ")
                && let Ok(i) = index.parse::<usize>()
                && let Some(a) = profile.achievements.get_mut(i)
                && a.unlocked
            {
                cx.world.interface_mut().seen_achievements.insert(a.id);
            }
            return profile.message(command);
        }
    }
    true
}
