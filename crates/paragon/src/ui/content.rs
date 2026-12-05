//! The content manager's start (`OnlineFeatures::Initialize` 0x0048AA40): the manager made (the tree's `content`, core's
//! `panels::content`) and refreshed at once (`ContentManager::Refresh(1, 1)` 0x004B0660), its installed list from the
//! add-in manager's records (`UpdateInstalledContentList` 0x004B0120). The records are the player's settings' AddIns.xml
//! as the add-in manager loads it (`LoadAddIns` 0x005FA760, paragon-data's `add_ins`), its folders the profile's
//! `AddIns\` (`ADDINS`) and the install's (`BUILD_ADDINS`, `EclipseGame` 0x0040F000's aliases).
//!
//! A record's `Authorized` (+0x15F) is set in the exe by the offer manager's entitlements (`AddParsedEntry` 0x005FA590,
//! `ParseEntitlementListResponse` 0x0049E6D0), which come from BioWare's servers; Paragon has none, and stands for them
//! with what it plays: an add-in installed, enabled and wholly readable (`Index::whole`, as `GetPRCEnabled` does). Inferred
//! (#169): how the GOG build authorizes its add-ins with no server, to be read against the running game.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::world::level::{GameDir, Install};
use bevy::prelude::*;

/// The settings' file the add-in manager reads (`OPTIONS` alias + L"AddIns.xml", 0x005FA760).
const ADD_INS_XML: &str = "AddIns.xml";
/// The profile's settings folder (the `OPTIONS` alias, `userDir + L"Settings\\"`).
const SETTINGS_FOLDER: &str = "Settings";
/// The add-ins' folder under the profile and under the install (`ADDINS` and `BUILD_ADDINS`: L"AddIns\\").
const ADD_INS_FOLDER: &str = "AddIns";

/// Startup: the content manager's installed list from the add-in manager's records. No settings file, or one that does not
/// read, leaves the list empty, as the exe's load does.
pub(crate) fn start(
    tree: Res<SharedTree>,
    install: Option<Res<Install>>,
    game: Option<Res<GameDir>>,
    talks: Option<Res<Talks>>,
) {
    let (Some(install), Some(game), Some(talks)) = (install, game, talks) else {
        return;
    };
    let profile = daolib_sys::profile_folder();
    let Some(xml) = profile
        .as_ref()
        .and_then(|p| std::fs::read(p.join(SETTINGS_FOLDER).join(ADD_INS_XML)).ok())
    else {
        return;
    };
    let dates = crate::ui::datetime::dates(&install.0, &talks);
    let date_pattern = crate::ui::datetime::date_pattern(&install.0);
    let profile_add_ins = profile.as_ref().map(|p| p.join(ADD_INS_FOLDER));
    let install_add_ins = game.0.join(ADD_INS_FOLDER);
    let records = paragon_data::add_ins::load_add_ins(
        &xml,
        &daolib_sys::language(),
        |date| paragon_core::gui::panels::datetime::parse_release_date(date, &dates, &date_pattern),
        |uid| paragon_data::add_ins::find_add_in_folder(profile_add_ins.as_deref(), &install_add_ins, uid),
        |uid| install.0.whole(uid),
        |name| install.0.has(name),
    );
    let Some(records) = records else {
        return;
    };
    info!("content manager: {} add-ins installed", records.len());
    tree.0.lock().unwrap().content.update_installed_content_list(&records);
}
