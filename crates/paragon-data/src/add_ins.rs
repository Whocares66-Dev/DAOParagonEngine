//! The add-in manager's records from the player's settings: the settings' AddIns.xml read (paragon-formats' `addins`),
//! each item made a record (`AddInsManager::ToAddInRecord` 0x005F3AB0) with its release date written in the locale
//! (`Online::ParseReleaseDate` 0x004AA890, called by `ParseAddInItem` 0x005F65C0), its folder looked for
//! (`FindAddInFolder` 0x005F0A90), and the load's rules applied (core's `app::add_ins::load_add_ins`).

mod offers;

pub use offers::load_offers;

use std::path::Path;

use paragon_core::app::add_ins::{AddInFolder, AddInRecord, DEFAULT_IMAGE};
use paragon_formats::addins::AddInItem;

/// The settings' file the add-in manager reads (`OPTIONS` alias + L"AddIns.xml", 0x005FA760).
const ADD_INS_XML: &str = "AddIns.xml";
/// The profile's settings folder (the `OPTIONS` alias, `userDir + L"Settings\\"`).
const SETTINGS_FOLDER: &str = "Settings";
/// The add-ins' folder under the profile and under the install (`ADDINS` and `BUILD_ADDINS`: L"AddIns\\").
const ADD_INS_FOLDER: &str = "AddIns";

/// The characters `ToAddInRecord` (0x005F3AB0) trims from both ends of a text (`Trim(L"\t\n ")`).
const TRIM: [char; 3] = ['\t', '\n', ' '];

fn trimmed(s: &str) -> String {
    s.trim_matches(TRIM).to_owned()
}

/// `AddInsManager::ToAddInRecord` (0x005F3AB0): the working entry made a record. The UID, the module, the title, the
/// description, the rating and its description, the URL and the release date trimmed; the image trimmed, or
/// [`DEFAULT_IMAGE`] where the item named none; the version, the game version and the publisher as they are; the type
/// by `wcstol`; the priority, the switches as read. `release_date` is the item's date as `ParseReleaseDate`
/// (0x004AA890) leaves it, read only for an item of a non-zero format (`ParseAddInItem` 0x005F65C0 calls it).
pub fn to_add_in_record(item: &AddInItem, release_date: impl Fn(&str) -> Option<String>) -> AddInRecord {
    let date = if item.format != 0 {
        release_date(&item.release_date).unwrap_or_else(|| item.release_date.clone())
    } else {
        item.release_date.clone()
    };
    AddInRecord {
        module: trimmed(&item.module),
        uid: trimmed(&item.uid),
        title: trimmed(&item.title),
        description: trimmed(&item.description),
        image: if item.image.is_empty() {
            DEFAULT_IMAGE.to_owned()
        } else {
            trimmed(&item.image)
        },
        rating: trimmed(&item.rating),
        rating_description: trimmed(&item.rating_description),
        url: trimmed(&item.url),
        release_date: trimmed(&date),
        version: item.version.clone(),
        game_version: item.game_version.clone(),
        publisher: item.publisher.clone(),
        kind: paragon_core::scripting::strings::wcstol(&item.kind),
        priority: item.priority,
        bioware: item.bioware,
        enabled: item.enabled,
        requires_authorization: item.requires_authorization,
        prereqs: item
            .prereqs
            .iter()
            .map(|p| (p.product_id, p.micro_content_id.clone(), p.title.clone()))
            .collect(),
        ..AddInRecord::default()
    }
}

/// `AddInsManager::FindAddInFolder` (0x005F0A90): the add-in's folder under the profile's `AddIns\` first, then under
/// the install's: found with something in it in either, found empty, or in neither. A folder found empty in the
/// profile's still has the install's looked at.
pub fn find_add_in_folder(profile_add_ins: Option<&Path>, install_add_ins: &Path, uid: &str) -> AddInFolder {
    let mut found = AddInFolder::Missing;
    for root in profile_add_ins.into_iter().chain([install_add_ins]) {
        let Some(folder) = find_dir_ci(root, uid) else {
            continue;
        };
        if std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_some()) {
            return AddInFolder::HasFiles;
        }
        found = AddInFolder::Empty;
    }
    found
}

/// The add-in manager's records from an AddIns.xml's bytes (`LoadAddIns` 0x005FA760): each item read in `locale`, made
/// a record with its date by `release_date`, kept or not by its completeness and its folder (`folder`), authorized
/// where `authorized` says, and the load's end run with `has_resource` (core's `load_add_ins`). None where the file
/// is not an add-in list.
pub fn load_add_ins(
    xml: &[u8],
    locale: &str,
    release_date: impl Fn(&str) -> Option<String>,
    folder: impl Fn(&str) -> AddInFolder,
    authorized: impl Fn(&str) -> bool,
    has_resource: impl Fn(&str) -> bool,
) -> Option<Vec<AddInRecord>> {
    let items = paragon_formats::addins::read(xml, locale)?;
    Some(load_items(&items, release_date, folder, authorized, has_resource))
}

fn load_items(
    items: &[AddInItem],
    release_date: impl Fn(&str) -> Option<String>,
    folder: impl Fn(&str) -> AddInFolder,
    authorized: impl Fn(&str) -> bool,
    has_resource: impl Fn(&str) -> bool,
) -> Vec<AddInRecord> {
    let entries: Vec<(AddInRecord, bool, AddInFolder)> = items
        .iter()
        .map(|item| {
            let complete = paragon_core::app::add_ins::is_complete(&item.uid, &item.kind, item.priority);
            // `AddParsedEntry` (0x005FA590) asks `FindAddInFolder` only of a complete entry, by its UID as read (`w0`).
            let found = if complete {
                folder(&item.uid)
            } else {
                AddInFolder::Missing
            };
            (to_add_in_record(item, &release_date), complete, found)
        })
        .collect();
    paragon_core::app::add_ins::load_add_ins(
        entries,
        authorized,
        paragon_core::app::add_ins::EXECUTABLE_VERSION,
        has_resource,
    )
}

/// Find a directory matching `name` case-insensitively inside `parent` (GOG ships `Addins/`, Windows creates `AddIns/`).
pub(crate) fn find_dir_ci(parent: &Path, name: &str) -> Option<std::path::PathBuf> {
    let direct = parent.join(name);
    if direct.is_dir() {
        return Some(direct);
    }
    std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
}

/// Find a regular file matching `name` case-insensitively inside `parent`.
pub(crate) fn find_file_ci(parent: &Path, name: &str) -> Option<std::path::PathBuf> {
    let direct = parent.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
}

/// Find `<game>/__support/userdocs/<file_name>` case-insensitively (GOG Ultimate Edition default userdocs).
pub(crate) fn find_userdocs_file(game: &Path, file_name: &str) -> Option<std::path::PathBuf> {
    let support = find_dir_ci(game, "__support")?;
    let userdocs = find_dir_ci(&support, "userdocs")?;
    find_file_ci(&userdocs, file_name)
}

/// Scan `<root>/*/manifest.xml` under the given add-in roots, deduplicating by lowercased UID (earlier roots win).
fn scan_manifests(roots: &[std::path::PathBuf], locale: &str) -> Vec<AddInItem> {
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut dirs: Vec<std::path::PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for dir in dirs {
            let Some(manifest) = find_file_ci(&dir, "manifest.xml") else {
                continue;
            };
            let Ok(bytes) = std::fs::read(&manifest) else {
                continue;
            };
            let Some(found) = paragon_formats::addins::read_manifest(&bytes, locale) else {
                continue;
            };
            for item in found {
                let key = item.uid.trim().to_ascii_lowercase();
                if !key.is_empty() && seen.insert(key) {
                    items.push(item);
                }
            }
        }
    }
    items
}

/// The add-in manager's records as `LoadAddIns` (0x005FA760) loads them at the start:
/// 1. `<profile>/Settings/AddIns.xml` (if present),
/// 2. `<game>/__support/userdocs/AddIns.xml` (GOG Ultimate Edition default),
/// 3. scanning each installed add-in folder's `manifest.xml` (`<profile>/AddIns` then `<game>/Addins`).
///
/// Each item's folder is looked for under the profile's `AddIns\` and the install's (`EclipseGame` 0x0040F000's
/// `ADDINS` and `BUILD_ADDINS`), authorized where the install reads the add-in whole (`install.whole(uid)`), its
/// release date made by `release_date`.
pub fn records(
    install: &paragon_assets::Index,
    game: &Path,
    release_date: impl Fn(&str) -> Option<String>,
) -> Option<Vec<AddInRecord>> {
    let profile = paragon_assets::profile_folder();
    records_with_profile(profile.as_deref(), install, game, release_date)
}

/// Like [`records`], with an explicit Documents profile directory (or `None` when none exists).
pub fn records_with_profile(
    profile: Option<&Path>,
    install: &paragon_assets::Index,
    game: &Path,
    release_date: impl Fn(&str) -> Option<String>,
) -> Option<Vec<AddInRecord>> {
    let profile_add_ins = profile.and_then(|p| find_dir_ci(p, ADD_INS_FOLDER));
    let install_add_ins = find_dir_ci(game, ADD_INS_FOLDER).unwrap_or_else(|| game.join(ADD_INS_FOLDER));
    let language = paragon_assets::language();
    let folder = |uid: &str| find_add_in_folder(profile_add_ins.as_deref(), &install_add_ins, uid);
    let authorized = |uid: &str| install.whole(uid);
    let has_resource = |name: &str| install.has(name);

    let profile_xml = profile
        .and_then(|p| find_dir_ci(p, SETTINGS_FOLDER))
        .and_then(|settings| find_file_ci(&settings, ADD_INS_XML))
        .and_then(|path| std::fs::read(path).ok());
    if let Some(xml) = profile_xml {
        return load_add_ins(&xml, &language, release_date, folder, authorized, has_resource);
    }

    if let Some(xml) = find_userdocs_file(game, ADD_INS_XML).and_then(|path| std::fs::read(path).ok()) {
        return load_add_ins(&xml, &language, release_date, folder, authorized, has_resource);
    }

    let mut roots = Vec::new();
    if let Some(dir) = &profile_add_ins {
        roots.push(dir.clone());
    }
    if install_add_ins.is_dir() {
        roots.push(install_add_ins.clone());
    }
    let items = scan_manifests(&roots, &language);
    if items.is_empty() {
        return None;
    }
    Some(load_items(&items, release_date, folder, authorized, has_resource))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: an AddIns.xml of three items of format 1: two complete and one with no type (incomplete).
    const FIXTURE: &str = r#"<AddInsList>
<AddInItem UID=" b " Name="B" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" Format="1" RequiresAuthorization="1">
<Title DefaultText="  Bee  "/><Image></Image><ReleaseDate>03/11/2009</ReleaseDate><GameVersion>1.0</GameVersion><Publisher DefaultText=" P "/><Type>1</Type>
</AddInItem>
<AddInItem UID="a" Priority="100" Enabled="1" Format="1"><Title DefaultText="A"/><Image>a_img</Image><Type>2</Type></AddInItem>
<AddInItem UID="c" Priority="50" Enabled="1" Format="1"><Title DefaultText="C"/></AddInItem>
</AddInsList>"#;

    /// `ToAddInRecord` (0x005F3AB0) trims the UID and the title but not the publisher, names an empty image
    /// "DefaultAddIn", and takes the release date as `ParseReleaseDate` gave it; `LoadAddIns` (0x005FA760) keeps the
    /// complete entries whose folders are found, by priority.
    #[test]
    fn to_add_in_record_0x005f3ab0_and_the_load_make_the_managers_records() {
        let records = load_add_ins(
            FIXTURE.as_bytes(),
            "en-us",
            |date| (date == "03/11/2009").then(|| "3/11/2009".to_owned()),
            |_| AddInFolder::HasFiles,
            |_| false,
            |name| name == "a_img.dds",
        )
        .unwrap();
        let uids: Vec<&str> = records.iter().map(|r| r.uid.as_str()).collect();
        assert_eq!(uids, ["a", "b"], "c has no type: incomplete");
        let b = &records[1];
        assert_eq!((b.title.as_str(), b.publisher.as_str()), ("Bee", " P "));
        assert_eq!(
            (b.image.as_str(), b.release_date.as_str()),
            (DEFAULT_IMAGE, "3/11/2009")
        );
        assert_eq!((b.kind, b.enabled, b.requires_authorization), (1, true, true));
        assert_eq!(records[0].image, "a_img");
    }

    #[test]
    fn records_falls_back_to_userdocs_and_sets_authorized_when_whole() {
        let root = std::env::temp_dir().join(format!("paragon-addins-fallback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");

        let addin_dir = game.join("Addins/dao_test_x/module/data");
        std::fs::create_dir_all(&addin_dir).unwrap();
        std::fs::write(addin_dir.join("test.gda"), b"gda").unwrap();

        let userdocs = game.join("__support/userdocs");
        std::fs::create_dir_all(&userdocs).unwrap();
        std::fs::write(
            userdocs.join("AddIns.xml"),
            r#"<AddInsList>
<AddInItem UID="DAO_TEST_X" Name="UserdocsX" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1" RequiresAuthorization="1">
  <Title DefaultText="From Userdocs"/><Type>2</Type>
</AddInItem>
</AddInsList>"#,
        )
        .unwrap();

        let install = paragon_assets::Index::build(&game, None, None).unwrap();
        assert!(install.whole("DAO_TEST_X"));

        // Profile lacks Settings/AddIns.xml -> falls back to __support/userdocs/AddIns.xml.
        let recs = records_with_profile(Some(&profile), &install, &game, |_| None).unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].uid, "DAO_TEST_X");
        assert_eq!(recs[0].title, "From Userdocs");
        assert!(recs[0].authorized);

        // Profile Settings/AddIns.xml takes precedence over __support/userdocs/AddIns.xml.
        std::fs::create_dir_all(profile.join("Settings")).unwrap();
        std::fs::write(
            profile.join("Settings/AddIns.xml"),
            r#"<AddInsList>
<AddInItem UID="DAO_TEST_X" Name="ProfileX" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1" RequiresAuthorization="1">
  <Title DefaultText="From Profile"/><Type>2</Type>
</AddInItem>
</AddInsList>"#,
        )
        .unwrap();
        let recs = records_with_profile(Some(&profile), &install, &game, |_| None).unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].title, "From Profile");
        assert!(recs[0].authorized);

        let _ = std::fs::remove_dir_all(&root);
    }
}
