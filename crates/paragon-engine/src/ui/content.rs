//! The content manager's start (`OnlineFeatures::Initialize` 0x0048AA40): the manager made (the tree's `content`,
//! core's `panels::content`) and refreshed at once (`ContentManager::Refresh(1, 1)` 0x004B0660), its installed list
//! from the add-in manager's records (`UpdateInstalledContentList` 0x004B0120). The records are the player's settings'
//! AddIns.xml as the add-in manager loads it (`LoadAddIns` 0x005FA760, paragon-data's `add_ins`), its folders the
//! profile's `AddIns\` (`ADDINS`) and the install's (`BUILD_ADDINS`, `EclipseGame` 0x0040F000's aliases).
//!
//! A record's `Authorized` (+0x15F) is set in the exe by the offer manager's entitlements (`AddParsedEntry` 0x005FA590,
//! `ParseEntitlementListResponse` 0x0049E6D0), which come from BioWare's servers; Paragon has none, and stands for them
//! with what it can play: an add-in installed and wholly readable (`Index::whole`), enabled or not, as the exe's
//! authorization is apart from a record's `enabled`. So an add-in turned off and on again in the content manager
//! (`AddInsManager::Disable` 0x005F6190, `EnableAddIn` 0x005F5F40) keeps the authorization it had at the start.
//! Inferred (#169): how the GOG build authorizes its add-ins with no server, to be read against the running game.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::world::level::{GameDir, Install};
use bevy::prelude::*;
use paragon_core::gui::tree::{ModuleInfo, Tree};
use std::path::Path;

/// Add-in `Type` value for standalone campaigns (`AddInRecord::addInType == 2`).
const CAMPAIGN_ADD_IN_TYPE: i32 = 2;

/// Rebuilds `tree.module_infos` (`Client.ModuleInfoList`), matching `CClientExoApp::RefreshModuleInfoList` (`0x005DCD00`):
/// 1. Non-`"single player"` module folders under `<game>/modules/` and `<profile>/modules/`.
/// 2. Enabled Type 2 (`kind == 2`) add-ins in `tree.content.installed` that are authorized
///    (`!requires_authorization || authorized`).
pub(crate) fn refresh_module_info_list(tree: &mut Tree, game: &Path, profile: Option<&Path>, locale: &str) {
    let mut list = paragon_data::add_ins::scan_module_folder_infos(game, profile, locale);
    for entry in &tree.content.installed {
        if entry.status
            && entry.kind == CAMPAIGN_ADD_IN_TYPE
            && (!entry.requires_authorization || entry.authorized)
            && !list.iter().any(|m| m.name.eq_ignore_ascii_case(&entry.uid))
        {
            list.push(ModuleInfo {
                name: entry.uid.clone(),
                display_name: entry.name.clone(),
                description: entry.description.clone(),
            });
        }
    }
    tree.module_infos = list;
}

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
    let mut tree = tree.lock();
    tree.content.refresh_offline(&records, &offers);
    refresh_module_info_list(&mut tree, &game.0, profile.as_deref(), &locale);
}

/// Messages sent by `prccontentmanager.gfx` for installed add-ins (`AddInEnable`, `AddInDisable`, `SetAddInSeen`).
pub(crate) fn message(message: &str, tree: &SharedTree, game: Option<&Path>) -> bool {
    let profile = paragon_assets::profile_folder();
    message_with_profile(message, tree, game, profile.as_deref())
}

/// Like [`message`], with an explicit Documents profile directory for testing.
pub(crate) fn message_with_profile(
    message: &str,
    tree: &SharedTree,
    game: Option<&Path>,
    profile: Option<&Path>,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let index = || args.split_whitespace().next().and_then(|s| s.parse::<usize>().ok());
    match name {
        "PRCContentManager.AddInEnable" | "PRCContentManager.AddInDisable" => {
            let enabled = name == "PRCContentManager.AddInEnable";
            if let Some(i) = index() {
                let mut t = tree.lock();
                if t.content.set_add_in_enabled(i, enabled) {
                    // The entry's authorization is the record's, set at the load whatever its `enabled` was
                    // (`AddParsedEntry` 0x005FA590): enabling changes the status alone, and the module list made after
                    // it (`ApplyChanges` 0x005F4610 ends in `RefreshModuleInfoList`) lists a campaign turned back on.
                    if let Some(uid) = t.content.installed.get(i).map(|e| e.uid.clone()) {
                        t.add_ins_dirty = true;
                        if let (Some(profile), Some(game)) = (profile, game)
                            && let Err(e) =
                                paragon_data::add_ins::set_add_in_enabled_in_profile(profile, game, &uid, enabled)
                        {
                            warn!("content manager: failed to persist AddIns.xml for {uid}: {e}");
                        }
                    }
                    if let Some(game) = game {
                        let locale = paragon_assets::language().to_ascii_lowercase();
                        refresh_module_info_list(&mut t, game, profile, &locale);
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::addins::AddInRecord;

    fn campaign_record(uid: &str, title: &str, desc: &str, enabled: bool, req_auth: bool, auth: bool) -> AddInRecord {
        AddInRecord {
            uid: uid.into(),
            title: title.into(),
            description: desc.into(),
            kind: 2,
            enabled,
            requires_authorization: req_auth,
            authorized: auth,
            ..AddInRecord::default()
        }
    }

    #[test]
    fn refresh_module_info_list_includes_only_enabled_authorized_type2_campaigns() {
        let root = std::env::temp_dir().join(format!("paragon-content-modlist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        std::fs::create_dir_all(&game).unwrap();

        let mut content_addon = campaign_record("DAO_PRC_CP_2", "The Stone Prisoner", "Shale", true, true, true);
        content_addon.kind = 1;
        let records = vec![
            content_addon,
            campaign_record("DAO_PRC_EP_1", "Dragon Age: Awakening", "Expansion", true, true, true),
            campaign_record("DAO_PRC_LEL", "Leliana's Song", "Prequel", false, true, true),
            campaign_record("DAO_PRC_DRK", "Darkspawn Chronicles", "What-if", true, true, false),
            campaign_record("PC_GAMER_TALE", "A Tale of Orzammar", "Promo", true, false, false),
        ];

        let mut tree = Tree::default();
        tree.content.refresh_offline(&records, &[]);
        refresh_module_info_list(&mut tree, &game, None, "en-us");

        let names: Vec<&str> = tree.module_infos.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["DAO_PRC_EP_1", "PC_GAMER_TALE"]);
        assert_eq!(tree.module_infos[0].display_name, "Dragon Age: Awakening");
        assert_eq!(tree.module_infos[0].description, "Expansion");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn add_in_enable_disable_persists_to_profile_addins_xml_and_refreshes_module_list() {
        let root = std::env::temp_dir().join(format!("paragon-content-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");

        let userdocs = game.join("__support/userdocs");
        std::fs::create_dir_all(&userdocs).unwrap();
        std::fs::write(
            userdocs.join("AddIns.xml"),
            r#"<?xml version="1.0" encoding="utf-8"?>
<AddInsList>
  <AddInItem UID="DAO_PRC_EP_1" Name="PRC_EP1" ExtendedModuleUID="" Priority="110" Enabled="1" Format="1" RequiresAuthorization="1">
    <Title DefaultText="Dragon Age: Awakening"/>
    <Description DefaultText="Awakening desc"/>
    <Type>2</Type>
  </AddInItem>
  <AddInItem UID="DAO_PRC_LEL" Name="PRC_LEL" ExtendedModuleUID="" Priority="120" Enabled="0" Format="1" RequiresAuthorization="1">
    <Title DefaultText="Leliana's Song"/>
    <Description DefaultText="Leliana desc"/>
    <Type>2</Type>
  </AddInItem>
</AddInsList>"#,
        )
        .unwrap();

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.content.refresh_offline(
                &[
                    campaign_record(
                        "DAO_PRC_EP_1",
                        "Dragon Age: Awakening",
                        "Awakening desc",
                        true,
                        true,
                        true,
                    ),
                    campaign_record("DAO_PRC_LEL", "Leliana's Song", "Leliana desc", false, true, true),
                ],
                &[],
            );
            refresh_module_info_list(&mut t, &game, Some(&profile), "en-us");
            assert_eq!(t.count("Client.ModuleInfoList"), 1);
            assert!(!t.add_ins_dirty);
        }

        // Disable Awakening (index 0): seeds <profile>/Settings/AddIns.xml from __support/userdocs, sets Enabled="0",
        // marks add_ins_dirty, and removes DAO_PRC_EP_1 from Client.ModuleInfoList immediately.
        assert!(message_with_profile(
            "PRCContentManager.AddInDisable 0",
            &tree,
            Some(&game),
            Some(&profile)
        ));
        {
            let t = tree.lock();
            assert!(t.add_ins_dirty);
            assert_eq!(t.count("Client.ModuleInfoList"), 0);
        }
        let xml_path = profile.join("Settings/AddIns.xml");
        assert!(xml_path.is_file());
        let parsed = paragon_formats::addins::read(&std::fs::read(&xml_path).unwrap(), "en-us").unwrap();
        assert!(!parsed.iter().find(|i| i.uid == "DAO_PRC_EP_1").unwrap().enabled);
        assert!(!parsed.iter().find(|i| i.uid == "DAO_PRC_LEL").unwrap().enabled);

        // Enable Leliana's Song (index 1): updates <profile>/Settings/AddIns.xml to Enabled="1" and refreshes list.
        assert!(message_with_profile(
            "PRCContentManager.AddInEnable 1",
            &tree,
            Some(&game),
            Some(&profile)
        ));
        {
            let t = tree.lock();
            assert_eq!(t.count("Client.ModuleInfoList"), 1);
            assert_eq!(t.get("Client.ModuleInfoList.0.Name").as_deref(), Some("DAO_PRC_LEL"));
        }
        let parsed = paragon_formats::addins::read(&std::fs::read(&xml_path).unwrap(), "en-us").unwrap();
        assert!(!parsed.iter().find(|i| i.uid == "DAO_PRC_EP_1").unwrap().enabled);
        assert!(parsed.iter().find(|i| i.uid == "DAO_PRC_LEL").unwrap().enabled);

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A campaign add-in disabled at the start and authorized (its files read whole) shall be in the module list as
    /// soon as the content manager enables it; one that needs authorization and has none shall stay out of it when
    /// enabled, its authorization unchanged by the enabling.
    #[test]
    fn enabling_a_campaign_disabled_at_the_start_lists_it_by_the_authorization_it_had() {
        let root = std::env::temp_dir().join(format!("paragon-content-reauth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");
        std::fs::create_dir_all(&game).unwrap();

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.content.refresh_offline(
                &[
                    campaign_record("DAO_PRC_LEL", "Leliana's Song", "Prequel", false, true, true),
                    campaign_record("DAO_PRC_DRK", "Darkspawn Chronicles", "What-if", false, true, false),
                ],
                &[],
            );
            refresh_module_info_list(&mut t, &game, Some(&profile), "en-us");
            assert_eq!(t.count("Client.ModuleInfoList"), 0);
        }

        assert!(message_with_profile(
            "PRCContentManager.AddInEnable 0",
            &tree,
            Some(&game),
            Some(&profile)
        ));
        {
            let t = tree.lock();
            assert!(t.content.installed[0].status && t.content.installed[0].authorized);
            assert_eq!(t.count("Client.ModuleInfoList"), 1);
            assert_eq!(t.get("Client.ModuleInfoList.0.Name").as_deref(), Some("DAO_PRC_LEL"));
        }

        assert!(message_with_profile(
            "PRCContentManager.AddInEnable 1",
            &tree,
            Some(&game),
            Some(&profile)
        ));
        {
            let t = tree.lock();
            assert!(t.content.installed[1].status && !t.content.installed[1].authorized);
            assert_eq!(t.count("Client.ModuleInfoList"), 1);
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
