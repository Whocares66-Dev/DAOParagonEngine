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

/// Refresh the journal’s installed and available content from the profile at startup.
pub(crate) fn start(
    tree: Res<SharedTree>,
    install: Option<Res<Install>>,
    game: Option<Res<GameDir>>,
    talks: Option<Res<Talks>>,
) {
    let (Some(install), Some(game), Some(talks)) = (install, game, talks) else {
        return;
    };
    let locale = paragon_assets::language().to_ascii_lowercase();
    let (dates, date_pattern, separators) = crate::ui::datetime::content_formats(&install.0, &talks, &locale);
    let release_date =
        |date: &str| paragon_core::gui::panels::datetime::parse_release_date(date, &dates, &date_pattern);
    let records = paragon_data::add_ins::records(&install.0, &game.0, release_date).unwrap_or_default();
    let profile = paragon_assets::profile_folder();
    let offers =
        paragon_data::add_ins::load_offers(profile.as_deref(), &game.0, &locale, release_date, separators, |name| {
            install.0.has(name)
        });
    tree.lock().content.refresh_offline(&records, &offers);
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
