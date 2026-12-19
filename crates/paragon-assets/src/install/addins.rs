//! The add-in manager's records as the install reads them: the profile's AddIns.xml found (with Paragon's fallbacks),
//! each item made a record (`AddInsManager::ToAddInRecord` 0x005F3AB0), its folder looked for (`FindAddInFolder`
//! 0x005F0A90), and the manager's load rules ([`load_add_ins`], 0x005FA760) run over them. The install index
//! mounts from these records and paragon-data's content screens show them: one load for both.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use paragon_formats::addins::{self, AddInItem, AddInRecord, DEFAULT_IMAGE, is_complete, to_add_in_record};
use paragon_formats::xml;
use paragon_math::parse::{wcstod_f32, wcstol};

use super::paths::{find_ci, folders_sorted};

/// Characters `OfferManager`'s `AddInItem::s_trimChars` trims from XML fields (`\t`, `\n`, space).
const OFFER_TRIM: [char; 3] = ['\t', '\n', ' '];

/// An offer of `offers.xml` as the install mounts it: its UID, the module it extends, its priority, its offer type
/// (`<Type>`), and whether its `<GameVersion>` passes `AddInItem::CheckGameVersion` (0x00497570).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OfferEntry {
    pub uid: String,
    pub extends: String,
    pub priority: i32,
    pub kind: i32,
    pub compatible: bool,
}

/// The image's two extensions `ResolveAddInImageName` (0x005F1350) tries, in order.
const IMAGE_EXTENSIONS: [&str; 2] = [".dds", ".png"];

/// The file version of the exe Paragon is (`PlatformWin32::GetExecutableVersion` 0x004142C0: the version resource's
/// FileVersion of DAOrigins.exe, the GOG build 1.05.13263.0; its build number is `BUILD_VERSION`'s, 0x33CF).
pub const EXECUTABLE_VERSION: &str = "1.05.13263.0";

/// What `AddInsManager::FindAddInFolder` (0x005F0A90) finds of an add-in's folder, under the profile's `AddIns\` (the
/// `ADDINS` alias) and then the install's (`BUILD_ADDINS`): none, a folder with nothing in it, or a folder with
/// something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddInFolder {
    Missing,
    Empty,
    HasFiles,
}

/// `AddInsManager::LoadAddIns` (0x005FA760) keeps records in priority order, given whether the
/// entry was complete ([`is_complete`]) and its folder:
/// - `AddParsedEntry` (0x005FA590): an incomplete entry, or one whose folder is missing, is no record of the list; one
///   whose folder holds nothing is kept disabled; `authorized` says whether the offer manager's entitlements name its
///   UID (the loop at 0x005FA650, case aside);
/// - the list sorted by priority (`std::sort` with `AddInRecordPriorityLess`, the exe's MSVC sort: equal priorities
///   keep the order that sort leaves them in);
/// - from the last record to the first, its image resolved (`ResolveAddInImageName` 0x005F1350: `has_resource` of the
///   image with each of [`IMAGE_EXTENSIONS`], else [`DEFAULT_IMAGE`]) and its game version checked against
///   `executable_version` ([`check_game_version`]), a record that fails it disabled.
pub fn load_add_ins(
    entries: impl IntoIterator<Item = (AddInRecord, bool, AddInFolder)>,
    authorized: impl Fn(&str) -> bool,
    executable_version: &str,
    has_resource: impl Fn(&str) -> bool,
) -> Vec<AddInRecord> {
    let kept: Vec<AddInRecord> = entries
        .into_iter()
        .filter(|(_, complete, folder)| *complete && *folder != AddInFolder::Missing)
        .map(|(mut record, _, folder)| {
            if folder == AddInFolder::Empty {
                record.enabled = false;
            }
            if authorized(&record.uid) {
                record.authorized = true;
            }
            record
        })
        .collect();
    let mut order: Vec<usize> = (0..kept.len()).collect();
    paragon_math::msvc_sort::sort(&mut order, |a, b| kept[*a].priority < kept[*b].priority);
    let mut records: Vec<AddInRecord> = order.into_iter().map(|i| kept[i].clone()).collect();
    for record in records.iter_mut().rev() {
        resolve_content_image(&mut record.image, &has_resource);
        record.meets_requirements = check_game_version(&record.game_version, executable_version);
        if !record.meets_requirements {
            record.enabled = false;
        }
    }
    records
}

/// The image lookup shared by installed add-ins and offers (0x005F1350 and 0x0049A7C0).
pub fn resolve_content_image(image: &mut String, has_resource: impl Fn(&str) -> bool) {
    if image.is_empty()
        || !IMAGE_EXTENSIONS
            .iter()
            .any(|ext| has_resource(&format!("{image}{ext}")))
    {
        DEFAULT_IMAGE.clone_into(image);
    }
}

/// `AddInRecord::CheckGameVersion` (0x005EDDE0): the version the add-in needs (`WideToFloat`, a float) is at most the
/// exe's, taken to its second point ("1.05.13263.0" is 1.05; `find` of '.' twice and `Left`) and read the same way.
pub fn check_game_version(needed: &str, executable_version: &str) -> bool {
    let second_point = executable_version
        .find('.')
        .and_then(|first| executable_version[first + 1..].find('.').map(|at| first + 1 + at))
        .unwrap_or(executable_version.len());
    wcstod_f32(needed) <= wcstod_f32(&executable_version[..second_point])
}

/// The type of an add-in of content (`AddInRecord::addInType` 1; 2 is a campaign of its own).
pub const CONTENT_ADD_IN: i32 = 1;

/// `AddInsManager::CollectEnabledAddInNames` (0x005F33F0) as `CCModule::PreloadCifResources` (0x00602780) calls it,
/// with `decorate` 1 (its one caller): the UID of each record, in the records' order, that is enabled, of type
/// [`CONTENT_ADD_IN`], and extends `module` (its module and `module` compared after `ToLowerAscii`), lowered and with
/// its spaces taken out; an empty UID is left out.
pub fn collect_enabled_add_in_names(records: &[AddInRecord], module: &str) -> Vec<String> {
    let module = module.to_ascii_lowercase();
    records
        .iter()
        .filter(|r| r.enabled && r.kind == CONTENT_ADD_IN && r.module.to_ascii_lowercase() == module)
        .map(|r| r.uid.to_ascii_lowercase().replace(' ', ""))
        .filter(|uid| !uid.is_empty())
        .collect()
}

/// `AddInsManager::FindAddInFolder` (0x005F0A90): the add-in's folder under the profile's `AddIns\` first, then under
/// the install's: found with something in it in either, found empty, or in neither. A folder found empty in the
/// profile's still has the install's looked at.
pub fn find_add_in_folder(profile_add_ins: Option<&Path>, install_add_ins: &Path, uid: &str) -> AddInFolder {
    let mut found = AddInFolder::Missing;
    for root in profile_add_ins.into_iter().chain([install_add_ins]) {
        let folder = find_ci(root, uid);
        if !folder.is_dir() {
            continue;
        }
        if fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_some()) {
            return AddInFolder::HasFiles;
        }
        found = AddInFolder::Empty;
    }
    found
}

/// The items the add-in manager loads, read in `locale`: the profile's `Settings/AddIns.xml` (`LoadAddIns` 0x005FA760
/// opens `OPTIONS` + "AddIns.xml" and keeps no item where its first element is not `AddInsList`).
///
/// Improvement over the exe: where the profile has no AddIns.xml (a player on macOS or Linux, or one whose Windows
/// Documents folder was never set up by the installer), the install's own `__support/userdocs/AddIns.xml` (the file
/// GOG's installer copies into the profile) is read instead, and where there is none either, each installed add-in
/// folder's `manifest.xml` (the profile's `AddIns/` first, then the install's), so the DLC the install holds is still
/// found. The exe creates an empty list there (`CreateDefaultAddInsXml` 0x005F16C0). Every item found this way goes
/// through the same record making and load rules as one of the profile's list.
pub fn add_in_items(game: &Path, documents: Option<&Path>, locale: &str) -> Vec<AddInItem> {
    if let Some(bytes) = settings_file(game, documents, "AddIns.xml") {
        return addins::read(&bytes, locale).unwrap_or_default();
    }
    let profile_add_ins = documents.map(|docs| find_ci(docs, "AddIns"));
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for root in profile_add_ins.into_iter().chain([find_ci(game, "Addins")]) {
        for (_, folder) in folders_sorted(&root) {
            let Ok(bytes) = fs::read(find_ci(&folder, "manifest.xml")) else {
                continue;
            };
            for item in addins::read_manifest(&bytes, locale).unwrap_or_default() {
                let key = item.uid.trim().to_ascii_lowercase();
                if !key.is_empty() && seen.insert(key) {
                    items.push(item);
                }
            }
        }
    }
    items
}

/// Part of `AddInsManager::LoadAddIns` (0x005FA760): the items made records, each kept or not by its completeness
/// (`IsComplete` 0x005EE150) and its folder (`AddParsedEntry` 0x005FA590 asks `FindAddInFolder` only of a complete
/// entry, by its UID as read), authorized where `authorized` says, and the load's end (sort, image, game version) run
/// with `has_resource`: paragon-math's `load_add_ins`.
pub fn add_in_records(
    items: &[AddInItem],
    release_date: impl Fn(&str) -> Option<String>,
    folder: impl Fn(&str) -> AddInFolder,
    authorized: impl Fn(&str) -> bool,
    has_resource: impl Fn(&str) -> bool,
) -> Vec<AddInRecord> {
    let entries: Vec<(AddInRecord, bool, AddInFolder)> = items
        .iter()
        .map(|item| {
            let complete = is_complete(&item.uid, &item.kind, item.priority);
            let found = if complete {
                folder(&item.uid)
            } else {
                AddInFolder::Missing
            };
            (to_add_in_record(item, &release_date), complete, found)
        })
        .collect();
    load_add_ins(entries, authorized, EXECUTABLE_VERSION, has_resource)
}

/// A settings file of the profile (`Settings/<name>`), else the install's `__support/userdocs/<name>` (see
/// [`add_in_items`]).
pub(super) fn settings_file(game: &Path, documents: Option<&Path>, name: &str) -> Option<Vec<u8>> {
    let profile = documents.map(|docs| find_ci(&find_ci(docs, "Settings"), name));
    let userdocs = find_ci(&find_ci(&find_ci(game, "__support"), "userdocs"), name);
    profile
        .into_iter()
        .chain([userdocs])
        .find(|path| path.is_file())
        .and_then(|path| fs::read(path).ok())
}

/// The mount slot and enabled flag of every add-in record: `LoadAddIns` (0x005FA760) mounts every record's root
/// folder non-recursively at `9000 - 7 * slot` from the last record regardless of `enabled` or game version (so its
/// `<Image>` icon resolves), while `MountResources` (0x005EF460) and `ApplyChanges` (0x005F4610) mount deeper
/// folders only for enabled records while still stepping past every record.
pub(super) fn add_in_slots(records: &[AddInRecord]) -> HashMap<String, (i32, bool)> {
    records
        .iter()
        .rev()
        .enumerate()
        .map(|(slot, record)| (record.uid.to_ascii_lowercase(), (slot as i32, record.enabled)))
        .collect()
}

fn offer_priority_order(offers: &[OfferEntry]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..offers.len()).collect();
    paragon_math::msvc_sort::sort(&mut order, |a, b| offers[*a].priority < offers[*b].priority);
    order
}

/// The offers in the order they are mounted (`OfferManager::LoadOffers` 0x004A3D40 sorts them by priority with the
/// exe's MSVC sort; mounted from the last).
pub(super) fn offer_order(offers: &[OfferEntry]) -> Vec<usize> {
    let mut order = offer_priority_order(offers);
    order.reverse();
    order
}

/// `OfferManager::GetAddInUidsForModule` (0x0049F830) as `CCModule::PreloadCifResources` (0x00602780) calls it, with
/// `stripSpaces = true`: each offer in ascending priority order (`addIns0` as sorted by `OfferManager::LoadOffers`
/// 0x004A3D40) with `offerType == 1` ([`CONTENT_ADD_IN`]) whose `extendedModuleUid` matches `module` (ASCII
/// case-insensitively), giving its UID lowered and with spaces removed; an empty UID is left out.
pub(super) fn offer_add_in_uids_for_module(offers: &[OfferEntry], module: &str) -> Vec<String> {
    offer_priority_order(offers)
        .into_iter()
        .map(|i| &offers[i])
        .filter(|o| o.kind == CONTENT_ADD_IN && o.extends.eq_ignore_ascii_case(module))
        .map(|o| o.uid.to_ascii_lowercase().replace(' ', ""))
        .filter(|uid| !uid.is_empty())
        .collect()
}

/// Whether `AddInsManager::FindAddInFolder` (0x005F0A90) picks `ADDINS:` (`Documents/AddIns/<uid>`) over
/// `BUILD_ADDINS:` (`Game/AddIns/<uid>`): true when the profile folder exists and contains at least one entry.
pub(super) fn profile_add_in_has_files(documents: Option<&Path>, uid: &str) -> bool {
    let Some(docs) = documents else {
        return false;
    };
    let folder = find_ci(&find_ci(docs, "AddIns"), uid);
    folder.is_dir() && fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some())
}

/// Parses one `<OfferItem>` following `AddInItem::ParseXml` (0x004A1080), `ParseOfferFields` (0x004A0010),
/// `IsComplete` (0x00498D90), and `CheckGameVersion` (0x00497570).
fn parse_offer_entry(e: &xml::Element) -> Option<OfferEntry> {
    let uid = e.attribute("UID")?.trim_matches(OFFER_TRIM);
    if uid.is_empty() {
        return None;
    }
    let attr_int = |name| e.attribute(name).filter(|v| !v.is_empty()).map_or(-1, wcstol);
    let elem_int = |name| {
        e.first_child_element(name)
            .map_or(-1, |child| wcstol(child.text().unwrap_or_default()))
    };
    let priority = attr_int("Priority");
    let presentation = attr_int("Presentation");
    let price = elem_int("Price");
    let kind = elem_int("Type");
    if [priority, presentation, price, kind].contains(&-1) {
        return None;
    }
    let trimmed_attr = |name| {
        e.attribute(name)
            .map(|v| v.trim_matches(OFFER_TRIM))
            .filter(|v| !v.is_empty())
    };
    let extends = trimmed_attr("ExtendedModuleUID")
        .or_else(|| trimmed_attr("ExtendedModuleName"))
        .unwrap_or("single player")
        .to_owned();
    let game_version = e
        .first_child_element("GameVersion")
        .and_then(xml::Element::text)
        .unwrap_or_default()
        .trim_matches(OFFER_TRIM);
    Some(OfferEntry {
        uid: uid.to_owned(),
        extends,
        priority,
        kind,
        compatible: check_game_version(game_version, EXECUTABLE_VERSION),
    })
}

/// The complete offers of the profile's `offers.xml` (or the install's userdocs copy, requiring an `<OfferList>` root),
/// else of each `Offers/*/manifest.xml` (profile `Offers/` first, then the install's).
pub(super) fn offers(game: &Path, documents: Option<&Path>) -> Vec<OfferEntry> {
    if let Some(bytes) = settings_file(game, documents, "offers.xml") {
        return xml::read(&bytes)
            .filter(|root| root.name == "OfferList")
            .map_or_default(|root| root.child_elements("OfferItem").filter_map(parse_offer_entry).collect());
    }
    let profile_offers = documents.map(|docs| find_ci(docs, "Offers"));
    let mut seen = HashSet::new();
    let mut offers = Vec::new();
    for root in profile_offers.into_iter().chain([find_ci(game, "Offers")]) {
        for (_, folder) in folders_sorted(&root) {
            let Ok(bytes) = fs::read(find_ci(&folder, "manifest.xml")) else {
                continue;
            };
            let Some(root) = xml::read(&bytes).filter(|root| root.name == "Manifest") else {
                continue;
            };
            for list in root.child_elements("OfferList").take(1) {
                for offer in list.child_elements("OfferItem").filter_map(parse_offer_entry) {
                    if seen.insert(offer.uid.to_ascii_lowercase()) {
                        offers.push(offer);
                    }
                }
            }
        }
    }
    offers
}

/// Returns the add-in's title in `locale` (`AddInRecord::GetLocalizedText` 0x005EDEE0, DAOLib's `TitleIn`):
/// ASCII-lowercases `locale`, takes the matching language slot or `"en-us"` for an unknown locale, never falls back
/// to `DefaultText`, and returns `""` when that slot is empty.
pub(crate) fn title_in<'r>(record: &'r AddInRecord, locale: &str) -> &'r str {
    let slot = addins::TITLE_LANGUAGES
        .iter()
        .position(|lang| lang.eq_ignore_ascii_case(locale))
        .unwrap_or(0);
    &record.titles[slot]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a record of a UID and priority, enabled, its image named for its UID, needing game version 1.0.
    fn record(uid: &str, priority: i32) -> AddInRecord {
        AddInRecord {
            uid: uid.into(),
            image: uid.into(),
            priority,
            enabled: true,
            game_version: "1.0".into(),
            ..AddInRecord::default()
        }
    }

    /// `AddParsedEntry` (0x005FA590): an incomplete entry, or one whose folder is missing, is no record; one whose
    /// folder is empty is kept disabled; one the entitlements name is authorized; and `LoadAddIns` (0x005FA760) sorts
    /// the kept records by priority.
    #[test]
    fn load_add_ins_0x005fa760_keeps_complete_entries_with_folders_by_priority() {
        let records = load_add_ins(
            [
                (record("c", 300), true, AddInFolder::HasFiles),
                (record("incomplete", 1), false, AddInFolder::HasFiles),
                (record("missing", 1), true, AddInFolder::Missing),
                (record("a", 100), true, AddInFolder::Empty),
                (record("b", 200), true, AddInFolder::HasFiles),
            ],
            |uid| uid == "b",
            EXECUTABLE_VERSION,
            |_| true,
        );
        let kept: Vec<(&str, bool, bool)> = records
            .iter()
            .map(|r| (r.uid.as_str(), r.enabled, r.authorized))
            .collect();
        assert_eq!(kept, [("a", false, false), ("b", true, true), ("c", true, false)]);
    }

    /// `ResolveAddInImageName` (0x005F1350): an image that is a resource as `.dds` or `.png` stays; another is
    /// "DefaultAddIn".
    #[test]
    fn resolve_add_in_image_name_0x005f1350_falls_back_to_the_default_image() {
        let records = load_add_ins(
            [
                (record("dds", 1), true, AddInFolder::HasFiles),
                (record("png", 2), true, AddInFolder::HasFiles),
                (record("none", 3), true, AddInFolder::HasFiles),
            ],
            |_| false,
            EXECUTABLE_VERSION,
            |name| name == "dds.dds" || name == "png.png",
        );
        let images: Vec<&str> = records.iter().map(|r| r.image.as_str()).collect();
        assert_eq!(images, ["dds", "png", DEFAULT_IMAGE]);
    }

    /// `CheckGameVersion` (0x005EDDE0): an add-in needing a version above the exe's, read to its second point (1.05 of
    /// 1.05.13263.0), fails and is disabled; one at or below passes, and text that reads as no number is 0, which
    /// passes.
    #[test]
    fn check_game_version_0x005edde0_compares_with_the_exes_major_and_minor() {
        assert!(check_game_version("1.05", EXECUTABLE_VERSION));
        assert!(check_game_version("1.04", EXECUTABLE_VERSION));
        assert!(check_game_version("V1.03", EXECUTABLE_VERSION));
        assert!(!check_game_version("1.06", EXECUTABLE_VERSION));
        let records = load_add_ins(
            [(
                AddInRecord {
                    game_version: "2.0".into(),
                    ..record("later", 1)
                },
                true,
                AddInFolder::HasFiles,
            )],
            |_| false,
            EXECUTABLE_VERSION,
            |_| true,
        );
        assert!(!records[0].meets_requirements && !records[0].enabled);
    }

    /// `CollectEnabledAddInNames` (0x005F33F0): an enabled add-in of content extending the module, whatever the case of
    /// either name, gives its UID lowered and without spaces, in the records' order; a disabled one, a campaign of its
    /// own, one extending another module and one with no UID give none.
    #[test]
    fn collect_enabled_add_in_names_0x005f33f0_names_the_modules_enabled_content() {
        let content = |uid: &str, module: &str| AddInRecord {
            module: module.into(),
            kind: CONTENT_ADD_IN,
            ..record(uid, 1)
        };
        let records = [
            content("DAO_PRC_CP_3", "Single Player"),
            AddInRecord {
                enabled: false,
                ..content("disabled", "single player")
            },
            AddInRecord {
                kind: 2,
                ..content("campaign", "single player")
            },
            content("elsewhere", "dao_prc_ep_1"),
            content("", "single player"),
            content("Feast Day 7", "single player"),
        ];
        assert_eq!(
            collect_enabled_add_in_names(&records, "single player"),
            ["dao_prc_cp_3", "feastday7"]
        );
    }

    /// `OfferManager::GetAddInUidsForModule` (0x0049F830): keeps `offerType == 1` offers extending `module` (ASCII
    /// case-insensitive), lowercased with spaces stripped, dropping empty UIDs, in ascending `priority` order
    /// (`OfferManager::LoadOffers` 0x004A3D40's `addIns0` order).
    #[test]
    fn offer_add_in_uids_for_module_0x0049f830_orders_by_ascending_priority_and_filters() {
        let offer = |uid: &str, extends: &str, priority: i32, kind: i32| OfferEntry {
            uid: uid.into(),
            extends: extends.into(),
            priority,
            kind,
            compatible: true,
        };
        let offers = [
            offer("DAO_PRC_OCP_2", "Single Player", 200, CONTENT_ADD_IN),
            offer("DAO_PRC_OCP_1", "single player", 100, CONTENT_ADD_IN),
            offer("Not Content", "single player", 50, 0),
            offer("Campaign Offer", "single player", 60, 2),
            offer("Other Module", "dao_prc_ep_1", 70, CONTENT_ADD_IN),
            offer("   ", "single player", 80, CONTENT_ADD_IN),
            offer("Offer With Spaces", "SINGLE PLAYER", 150, CONTENT_ADD_IN),
        ];
        assert_eq!(
            offer_add_in_uids_for_module(&offers, "Single Player"),
            ["dao_prc_ocp_1", "offerwithspaces", "dao_prc_ocp_2"]
        );
    }
}
