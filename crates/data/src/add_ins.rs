//! The add-in manager's records from the player's settings: the settings' AddIns.xml read (paragon-formats' `addins`),
//! each item made a record (`AddInsManager::ToAddInRecord` 0x005F3AB0) with its release date written in the locale
//! (`Online::ParseReleaseDate` 0x004AA890, called by `ParseAddInItem` 0x005F65C0), its folder looked for
//! (`FindAddInFolder` 0x005F0A90), and the load's rules applied (core's `app::add_ins::load_add_ins`).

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
        let folder = root.join(uid);
        if !folder.is_dir() {
            continue;
        }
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
    Some(paragon_core::app::add_ins::load_add_ins(
        entries,
        authorized,
        paragon_core::app::add_ins::EXECUTABLE_VERSION,
        has_resource,
    ))
}

/// The add-in manager's records as `LoadAddIns` (0x005FA760) loads them at the start: the player's settings' AddIns.xml
/// (the profile's `Settings\`, [`paragon_assets::profile_folder`]) in the game's language, each item's folder looked for
/// under the profile's `AddIns\` and the install's (`EclipseGame` 0x0040F000's `ADDINS` and `BUILD_ADDINS`), authorized
/// where the install reads the add-in whole (where the exe asks the offer manager's entitlements, Paragon asks the
/// content manager), its release date made by `release_date`. None where there is no settings file or it does not
/// parse, as the exe's load leaves the list empty.
pub fn records(
    install: &paragon_assets::Index,
    game: &Path,
    release_date: impl Fn(&str) -> Option<String>,
) -> Option<Vec<AddInRecord>> {
    let profile = paragon_assets::profile_folder();
    let xml = std::fs::read(profile.as_ref()?.join(SETTINGS_FOLDER).join(ADD_INS_XML)).ok()?;
    let profile_add_ins = profile.as_ref().map(|p| p.join(ADD_INS_FOLDER));
    let install_add_ins = game.join(ADD_INS_FOLDER);
    load_add_ins(
        &xml,
        &paragon_assets::language(),
        release_date,
        |uid| find_add_in_folder(profile_add_ins.as_deref(), &install_add_ins, uid),
        |uid| install.whole(uid),
        |name| install.has(name),
    )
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
}
