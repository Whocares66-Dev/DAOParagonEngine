//! The add-in manager's records (`AddInsManager`, EclipseGame's list of 0x2A4-byte `AddInRecord`s): what its load
//! (`LoadAddIns` 0x005FA760) keeps of the settings' AddIns.xml, in the order it keeps them, and what each record says.
//! The file's reading is paragon-formats' `addins`; the entry made a record (`ToAddInRecord` 0x005F3AB0) is
//! paragon-data's; here the rules: which entries become records (`IsComplete` 0x005EE150, `AddParsedEntry` 0x005FA590),
//! their order (the `std::sort` by priority) and what the load's end checks of each (`ResolveAddInImageName`
//! 0x005F1350, `AddInRecord::CheckGameVersion` 0x005EDDE0).
//!
//! Left: the folders' mounting at the load's end (`AddFolderSource`, the 9000 − 7*i* priorities: the install's resource
//! order, DAOLib dev/FILES.md, Paragon's index's), the mount state a reload carries over (`saved`, 0x005FA760's tail: a
//! first load has none), and the records an incomplete or folderless entry goes to instead (`records10`, `entries20`),
//! which nothing Paragon answers reads.

use crate::scripting::strings::{wcstod_f32, wcstol};

/// The image an add-in shows where its own is not a resource (`ResolveAddInImageName` 0x005F1350, and `ToAddInRecord`
/// 0x005F3AB0 for an item with no `Image`): L"DefaultAddIn".
pub const DEFAULT_IMAGE: &str = "DefaultAddIn";

/// The image's two extensions `ResolveAddInImageName` (0x005F1350) tries, in order.
const IMAGE_EXTENSIONS: [&str; 2] = [".dds", ".png"];

/// The file version of the exe Paragon is (`PlatformWin32::GetExecutableVersion` 0x004142C0: the version resource's
/// FileVersion of DAOrigins.exe, the GOG build 1.05.13263.0; its build number is `BUILD_VERSION`'s, 0x33CF).
pub const EXECUTABLE_VERSION: &str = "1.05.13263.0";

/// An add-in record (`AddInRecord`, 0x2A4 bytes): what the content manager and the rules read of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddInRecord {
    /// The module it extends (+0x00).
    pub module: String,
    /// Its UID (+0x1C).
    pub uid: String,
    /// Its title in the game's language (+0x38).
    pub title: String,
    /// Its description (+0x54), image (+0x70), rating (+0x8C), rating's description (+0xA8), URL (+0xC4), release date
    /// (+0xE0, as `ParseReleaseDate` 0x004AA890 left it), version (+0xFC), the game version it needs (+0x118) and
    /// publisher (+0x134).
    pub description: String,
    pub image: String,
    pub rating: String,
    pub rating_description: String,
    pub url: String,
    pub release_date: String,
    pub version: String,
    pub game_version: String,
    pub publisher: String,
    /// Its type (+0x14C, `Type` read by `wcstol`): 1 an add-in of content, 2 a campaign.
    pub kind: i32,
    /// Its `Priority` (+0x154), the key of the load's sort.
    pub priority: i32,
    /// BioWare content (+0x15C), enabled (+0x15D), requires authorization (+0x15E), authorized (+0x15F), had
    /// authentication failures (+0x160).
    pub bioware: bool,
    pub enabled: bool,
    pub requires_authorization: bool,
    pub authorized: bool,
    pub had_authentication_failures: bool,
    /// Its details viewed (+0x174), from the profile's saved add-in state.
    pub details_viewed: bool,
    /// The manager's core and module mounts (+0x175, +0x176).
    pub core_mounted: bool,
    pub module_mounted: bool,
    /// The game version check's result (+0x177, `CheckGameVersion` 0x005EDDE0).
    pub meets_requirements: bool,
    /// Its prerequisites (+0x294): each one's product id, micro-content id and title.
    pub prereqs: Vec<(i32, String, String)>,
}

/// The two lists the PRC commands query, before the journal filters offers for display.
#[derive(Default)]
pub struct Prc {
    pub add_ins: Vec<AddInRecord>,
    pub has_offers: bool,
}

impl AddInRecord {
    fn authorized_to_mount(&self) -> bool {
        self.enabled && (!self.requires_authorization || self.authorized)
    }
}

impl Prc {
    /// The mounts at campaign start. ApplyChanges (0x005F4610) sets coreMounted for each eligible record.
    /// MountResources (0x005EF460) sets moduleMounted for those extending this module, even if a folder
    /// source failed. The index owns the sources and is rebuilt for a different campaign, so there are
    /// no nested mount counts or reloads of the same manager here.
    pub fn for_campaign(mut add_ins: Vec<AddInRecord>, has_offers: bool, campaign: &str) -> Self {
        for record in &mut add_ins {
            record.core_mounted = record.authorized_to_mount() && record.meets_requirements;
            record.module_mounted = record.core_mounted && record.module.eq_ignore_ascii_case(campaign);
        }
        Self { add_ins, has_offers }
    }

    /// `GetPRCEnabled` (0x0066D6D0) checks the first exact UID match, including both mount flags.
    pub fn get_prc_enabled(&self, uid: &str) -> bool {
        self.add_ins
            .iter()
            .find(|r| r.uid == uid)
            .is_some_and(|r| r.authorized_to_mount() && r.core_mounted && r.module_mounted)
    }

    /// `IsPRCAvailable` (0x0066D930) counts either manager's records, including disabled add-ins.
    pub fn is_prc_available(&self) -> bool {
        !self.add_ins.is_empty() || self.has_offers
    }
}

/// What `AddInsManager::FindAddInFolder` (0x005F0A90) finds of an add-in's folder, under the profile's `AddIns\` (the
/// `ADDINS` alias) and then the install's (`BUILD_ADDINS`): none, a folder with nothing in it, or a folder with
/// something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddInFolder {
    Missing,
    Empty,
    HasFiles,
}

/// `AddInsManager::IsComplete` (0x005EE150): the working entry has a UID, a type other than -1 (its text read by
/// `wcstol`) and a priority other than -1.
pub fn is_complete(uid: &str, kind: &str, priority: i32) -> bool {
    const UNSET: i32 = -1;
    !uid.is_empty() && wcstol(kind) != UNSET && priority != UNSET
}

/// The records `AddInsManager::LoadAddIns` (0x005FA760) keeps, in its order, from each entry's record, whether the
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
    crate::msvc_sort::sort(&mut order, |a, b| kept[*a].priority < kept[*b].priority);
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
    f64::from(wcstod_f32(needed)) <= f64::from(wcstod_f32(&executable_version[..second_point]))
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

    /// GetPRCEnabled (0x0066D6D0) stops at the first exact match, checking each flag independently.
    #[test]
    fn prc_requires_both_mounts_and_any_required_authorization() {
        let mounted = AddInRecord {
            enabled: true,
            core_mounted: true,
            module_mounted: true,
            ..record("DLC", 1)
        };
        for first in [
            AddInRecord {
                enabled: false,
                ..mounted.clone()
            },
            AddInRecord {
                requires_authorization: true,
                ..mounted.clone()
            },
            AddInRecord {
                core_mounted: false,
                ..mounted.clone()
            },
            AddInRecord {
                module_mounted: false,
                ..mounted.clone()
            },
        ] {
            let mut prc = Prc {
                add_ins: vec![first, mounted.clone()],
                has_offers: false,
            };
            assert!(prc.is_prc_available());
            assert!(!prc.get_prc_enabled("DLC"));
            prc.add_ins.reverse();
            assert!(prc.get_prc_enabled("DLC"));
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

    /// `IsComplete` (0x005EE150): a UID, a type other than -1 and a priority other than -1.
    #[test]
    fn is_complete_0x005ee150_needs_uid_type_and_priority() {
        assert!(is_complete("x", "1", 100));
        assert!(!is_complete("", "1", 100));
        assert!(!is_complete("x", "-1", 100));
        assert!(!is_complete("x", "1", -1));
    }
}
