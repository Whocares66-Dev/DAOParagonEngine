//! The content manager's start (`OnlineFeatures::Initialize` 0x0048AA40): the manager made (the tree's `content`,
//! core's `panels::content`) and refreshed at once (`ContentManager::Refresh(1, 1)` 0x004B0660), its installed list
//! from the add-in manager's records (`UpdateInstalledContentList` 0x004B0120). The records are the player's settings'
//! AddIns.xml as the add-in manager loads it (`LoadAddIns` 0x005FA760, paragon-data's `add_ins`), its folders the
//! profile's `AddIns\` (`ADDINS`) and the install's (`BUILD_ADDINS`, `EclipseGame` 0x0040F000's aliases).
//!
//! A record's `Authorized` (+0x15F) is set in the exe by the offer manager's entitlements (`AddParsedEntry` 0x005FA590,
//! `ParseEntitlementListResponse` 0x0049E6D0), which come from BioWare's servers; Paragon has none, and stands for them
//! with what it plays: an add-in installed, enabled and wholly readable (`Index::whole`, as `GetPRCEnabled` does).
//! Inferred (#169): how the GOG build authorizes its add-ins with no server, to be read against the running game.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::world::level::{GameDir, Install};
use bevy::prelude::*;

/// Startup: the content manager's installed list from the add-in manager's records. No settings file, or one that fails
/// to parse, leaves the list empty, as the exe's load does.
pub(crate) fn start(
    tree: Res<SharedTree>,
    install: Option<Res<Install>>,
    game: Option<Res<GameDir>>,
    talks: Option<Res<Talks>>,
) {
    let (Some(install), Some(game), Some(talks)) = (install, game, talks) else {
        return;
    };
    let dates = crate::ui::datetime::dates(&install.0, &talks);
    let date_pattern = crate::ui::datetime::date_pattern(&install.0);
    let records = paragon_data::add_ins::records(&install.0, &game.0, |date| {
        paragon_core::gui::panels::datetime::parse_release_date(date, &dates, &date_pattern)
    });
    let Some(records) = records else {
        return;
    };
    info!("content manager: {} add-ins installed", records.len());
    tree.lock().content.update_installed_content_list(&records);
}

/// Messages sent by `prccontentmanager.gfx` for installed add-ins (`AddInEnable`, `AddInDisable`, `SetAddInSeen`).
pub(crate) fn message(message: &str, tree: &SharedTree) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let index = || args.split_whitespace().next().and_then(|s| s.parse::<usize>().ok());
    match name {
        "PRCContentManager.AddInEnable" => {
            if let Some(i) = index() {
                tree.lock().content.set_add_in_enabled(i, true);
            }
            true
        }
        "PRCContentManager.AddInDisable" => {
            if let Some(i) = index() {
                tree.lock().content.set_add_in_enabled(i, false);
            }
            true
        }
        "PRCGUIShared.SetAddInSeen" => {
            if let Some(i) = index() {
                tree.lock().content.set_add_in_seen(i);
            }
            true
        }
        _ => false,
    }
}
