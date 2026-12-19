mod rims;

use std::cmp::Ordering;
use std::collections::HashMap;

use paragon_formats::resources::{Kind, source_order};

use super::addins::{add_in_slots, offer_order, profile_add_in_has_files};
use super::paths::extension;
use super::{Base, CopyRecord, InstallIndex, LOOSE, Options, Source, SourceKind, Unused};

/// Priority constants matching `Install.cpp` (read from `DAOrigins.exe`).
const PRIO_PLAYERS_OVERRIDE: i32 = 0;
const PRIO_GAME_OVERRIDE: i32 = 1;
const PRIO_PLUGIN_FOLDER: i32 = 2;
const PRIO_ADDIN_BASE: i32 = 9_000;
const PRIO_ADDIN_STEP: i32 = 7;
const PRIO_IN_GAME_FOLDER: i32 = 10_000;
const PRIO_OFFER_BASE: i32 = 200_000;
const PRIO_PACKAGE_BASE: i32 = 70_000;
const PRIO_PACKAGE_STEP: i32 = 100;

impl InstallIndex {
    /// Orders copies of a single resource using current campaign/override priorities (used to select the winning
    /// campaign `.cif` before reading its package list).
    pub(super) fn order_one(&mut self, name: &str) {
        let Some(idx) = self.find_index(name) else {
            return;
        };
        let mut copies = std::mem::take(&mut self.resources[idx].1);
        let placer = Placer::new(self);
        let mut path = String::new();
        let other_lang = is_other_language(name, &self.options.language);
        for copy in &mut copies {
            // A registered area archive cannot supply the CIF that would request its own load.
            if copy.archive != LOOSE && extension(self.where_is(copy)).eq_ignore_ascii_case("rim") {
                copy.unused = Unused::Folder;
                continue;
            }
            let mut place = placer.of(self, copy.source, self.where_is(copy), &mut path);
            if copy.archive != LOOSE && place.unused == Unused::No && !place.recursive {
                place.unused = Unused::Folder;
            }
            copy.priority = place.priority;
            copy.unused = if place.unused == Unused::No && other_lang {
                Unused::Language
            } else {
                place.unused
            };
        }
        copies.sort_by(|a, b| compare_copies(self, a, b));
        self.resources[idx].1 = copies;
    }

    pub(super) fn order(&mut self) {
        let rims = rims::Loads::for_campaign(self);
        // Take resources out briefly so we can borrow `self` immutably while computing placements.
        let mut resources = std::mem::take(&mut self.resources);
        let placer = Placer::new(self);

        let mut path = String::new();
        let mut of_archive: Vec<_> = self
            .archives
            .iter()
            .map(|archive| {
                let mut place = placer.of(self, archive.source, &archive.path, &mut path);
                // `DirectorySource::Scan` (0x004CF690) only opens `.erf` and registers `.rim` when
                // `includeSubfolders == 1`.
                if place.unused == Unused::No && !place.recursive {
                    place.unused = Unused::Folder;
                }
                place
            })
            .collect();
        rims.mount(self, &mut of_archive);

        for (name, copies) in &mut resources {
            let other_lang = is_other_language(name, &self.options.language);
            copies.retain_mut(|copy| {
                let place = if copy.archive == LOOSE {
                    placer.of(self, copy.source, self.where_is(copy), &mut path)
                } else {
                    of_archive[copy.archive as usize]
                };
                if place.unused == Unused::Unmounted {
                    return false;
                }
                copy.priority = place.priority;
                copy.unused = if place.unused == Unused::No && other_lang {
                    Unused::Language
                } else {
                    place.unused
                };
                true
            });

            // Equal copies keep their walk order, including duplicate entries in one archive.
            copies.sort_by(|a, b| compare_copies(self, a, b));
        }
        resources.retain(|(_, copies)| !copies.is_empty());
        self.resources = resources;
    }
}

#[derive(Clone, Copy)]
struct Place {
    priority: i32,
    unused: Unused,
    recursive: bool,
}

impl Place {
    const fn active(priority: i32) -> Self {
        Self {
            priority,
            unused: Unused::No,
            recursive: true,
        }
    }

    const fn non_recursive(priority: i32) -> Self {
        Self {
            priority,
            unused: Unused::No,
            recursive: false,
        }
    }

    fn selected(priority: i32, tail: &[&str], wanted: &str, miss: Unused) -> Self {
        if matches!(tail, [actual, _, ..] if *actual == wanted) {
            Self::active(priority)
        } else {
            Self::unused(priority, miss)
        }
    }

    const fn unused(priority: i32, unused: Unused) -> Self {
        Self {
            priority,
            unused,
            recursive: true,
        }
    }
}

pub(super) fn compare_copies(index: &InstallIndex, a: &CopyRecord, b: &CopyRecord) -> Ordering {
    let active = |copy: &CopyRecord| matches!(copy.unused, Unused::No | Unused::Level);
    active(b)
        .cmp(&active(a))
        .then_with(|| source_order(sort_key(index, a), sort_key(index, b)))
}

fn is_non_recursive_loose(source: &Source, dir: &str) -> bool {
    let rel = dir
        .split_at_checked(source.folder.len())
        .and_then(|(prefix, rest)| {
            prefix
                .eq_ignore_ascii_case(&source.folder)
                .then(|| rest.strip_prefix('/').or_else(|| rest.is_empty().then_some("")))
                .flatten()
        })
        .unwrap_or(dir);
    match source.kind {
        SourceKind::Core => source.base == Base::Game && rel.eq_ignore_ascii_case("env"),
        SourceKind::Package => rel.eq_ignore_ascii_case("env"),
        SourceKind::Campaign | SourceKind::Module => source.base == Base::Game && rel.is_empty(),
        SourceKind::AddIn => rel.is_empty() || rel.eq_ignore_ascii_case("module"),
        SourceKind::Offer => rel.is_empty() || rel.eq_ignore_ascii_case("core") || rel.eq_ignore_ascii_case("module"),
        SourceKind::Override | SourceKind::Plugin => false,
    }
}

fn sort_key<'a>(index: &'a InstallIndex, copy: &CopyRecord) -> (u32, Kind, &'a str) {
    let path = index.where_is(copy);
    let priority = copy.priority as u32;
    if copy.archive == LOOSE {
        let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        let kind = if is_non_recursive_loose(&index.sources[copy.source as usize], dir) {
            Kind::Folder
        } else {
            Kind::FolderRanked
        };
        return (priority, kind, dir);
    }
    let kind = if extension(path).eq_ignore_ascii_case("rim") {
        Kind::Rim
    } else {
        Kind::Erf
    };
    (priority, kind, path)
}

struct Placer<'a> {
    addin_slots: HashMap<String, (i32, bool)>,
    offer_slots: HashMap<String, (i32, usize)>,
    campaign: &'a str,
    active_campaign_is_addin: bool,
}

impl<'a> Placer<'a> {
    fn new(index: &'a InstallIndex) -> Self {
        let addin_slots = add_in_slots(&index.addins);
        let mut offer_slots = HashMap::new();
        for (slot, i) in offer_order(&index.offers).into_iter().enumerate() {
            offer_slots
                .entry(index.offers[i].uid.to_ascii_lowercase())
                .or_insert((slot as i32, i));
        }
        let campaign = index.options.campaign.as_str();
        let active_campaign_is_addin = !campaign.is_empty()
            && index
                .addins
                .iter()
                .any(|item| item.enabled && item.kind == 2 && item.uid.eq_ignore_ascii_case(campaign));
        Self {
            addin_slots,
            offer_slots,
            campaign,
            active_campaign_is_addin,
        }
    }

    fn of(&self, index: &InstallIndex, source_id: u32, file: &str, path: &mut String) -> Place {
        let source = &index.sources[source_id as usize];
        match source.kind {
            SourceKind::Override => {
                return Place::active(if source.base == Base::Documents {
                    PRIO_PLAYERS_OVERRIDE
                } else {
                    PRIO_GAME_OVERRIDE
                });
            }
            SourceKind::Plugin => return Place::active(PRIO_PLUGIN_FOLDER),
            _ => {}
        }

        let file = file
            .split_at_checked(source.folder.len())
            .and_then(|(prefix, rest)| {
                prefix
                    .eq_ignore_ascii_case(&source.folder)
                    .then(|| rest.strip_prefix('/'))
                    .flatten()
            })
            .unwrap_or(file);
        path.clear();
        path.push_str(file);
        path.make_ascii_lowercase();

        // Placement looks at up to four components, plus the leading core/module component of an add-in or offer.
        let mut components = [""; 5];
        let mut count = 0;
        for (slot, part) in components.iter_mut().zip(path.split('/').filter(|s| !s.is_empty())) {
            *slot = part;
            count += 1;
        }
        let parts = &components[..count];
        let options = &index.options;

        match source.kind {
            SourceKind::Core => core_place(parts, options, source.base),
            SourceKind::Package => {
                let uid = source.uid.as_str();
                if let Some(slot) = index.packages.iter().position(|p| p == uid) {
                    package_place(parts, PRIO_PACKAGE_BASE + PRIO_PACKAGE_STEP * (slot as i32), options)
                } else {
                    let mut found = package_place(parts, PRIO_PACKAGE_BASE, options);
                    found.unused = Unused::Campaign;
                    found
                }
            }
            SourceKind::Campaign | SourceKind::Module => {
                let mut found = campaign_place(parts, options, source.base);
                if found.unused == Unused::No
                    && (self.active_campaign_is_addin || !source.uid.eq_ignore_ascii_case(self.campaign))
                {
                    found.unused = Unused::Campaign;
                }
                found
            }
            SourceKind::AddIn => {
                let Some(item) = source.addin.map(|i| &index.addins[i]) else {
                    return Place::unused(PRIO_ADDIN_BASE, Unused::Disabled);
                };
                self.addin_copy(index, source, item, parts, options)
            }
            SourceKind::Offer => self.offer_copy(index, source, parts, options),
            SourceKind::Override | SourceKind::Plugin => unreachable!(),
        }
    }

    fn addin_copy(
        &self,
        index: &InstallIndex,
        source: &Source,
        item: &paragon_formats::addins::AddInRecord,
        parts: &[&str],
        options: &Options,
    ) -> Place {
        let uid = source.uid.as_str();
        let Some(&(slot, enabled)) = self.addin_slots.get(uid) else {
            return Place::unused(PRIO_ADDIN_BASE, Unused::Disabled);
        };
        let in_game = source.base == Base::Game;
        let base = PRIO_ADDIN_BASE - PRIO_ADDIN_STEP * slot + if in_game { PRIO_IN_GAME_FOLDER } else { 0 };
        // `AddInsManager::LoadAddIns` (0x005FA760) mounts every record's root folder non-recursively before
        // `CheckGameVersion` and regardless of `enabled` so `<Image>` resolves, and never releases it on disable.
        if parts.len() < 2 {
            return Place::non_recursive(base);
        }
        if !enabled {
            return Place::unused(base, Unused::Disabled);
        }
        let rest = &parts[1..];
        match parts[0] {
            "core" => match item.kind {
                0 => {
                    if rest.first() == Some(&"textures") {
                        texture_place(&rest[1..], &options.textures, base - 3, base - 3)
                    } else {
                        Place::unused(base, Unused::Folder)
                    }
                }
                1 | 2 => addin_core_place(rest, base, Some(base - 3), false, options),
                _ => Place::unused(base, Unused::Folder),
            },
            "module" => {
                // `CClientExoApp::BuildModulePath` (0x005D4550) and `AddInsManager::IsModuleAddInEnabled` (0x005EF0B0):
                // a standalone campaign add-in (`addInType == 2`) matching the active campaign mounts as the module
                // from `ADDINS:` if the profile folder has files, else `BUILD_ADDINS:`, at 50000..=50008 (because
                // `LoadModuleResources` 0x005FCE80 calls `AddSource` for `forWrite = 0` first and `forWrite = 1`
                // deduplicates against the identical path in `ResMan::AddSource` 0x004C7EA0).
                if !self.campaign.is_empty() && item.kind == 2 && uid.eq_ignore_ascii_case(self.campaign) {
                    if in_game && profile_add_in_has_files(index.documents.as_deref(), &item.uid) {
                        return Place::unused(50_008, Unused::Folder);
                    }
                    return campaign_place(rest, options, Base::Game);
                }
                let mut found = addin_module_place(rest, base, options);
                if found.unused == Unused::No
                    && (self.campaign.is_empty() || !item.module.eq_ignore_ascii_case(self.campaign))
                {
                    found.unused = Unused::Campaign;
                }
                found
            }
            folder if item.kind == 0 && folder.eq_ignore_ascii_case(&item.uid) => Place::active(base),
            _ => Place::unused(base, Unused::Folder),
        }
    }

    /// Places a file under `Offers/<uid>/` matching `OfferManager::LoadOffers` (0x004A3D40),
    /// `OfferManager::RegisterAddInSources` (0x0049AA90), `OfferManager::ApplyTextureQuality` (0x00498DC0),
    /// and `OfferManager::SetAddInModuleSources` (0x00499A30).
    fn offer_copy(&self, index: &InstallIndex, source: &Source, parts: &[&str], options: &Options) -> Place {
        let uid = source.uid.as_str();
        let Some(&(slot, offer_idx)) = self.offer_slots.get(uid) else {
            return Place::unused(PRIO_OFFER_BASE, Unused::Disabled);
        };
        let offer = &index.offers[offer_idx];
        let base = PRIO_OFFER_BASE - PRIO_ADDIN_STEP * slot;
        if parts.len() < 2 {
            return Place::non_recursive(base);
        }
        if !offer.compatible {
            return Place::unused(base, Unused::Disabled);
        }
        let rest = &parts[1..];
        match parts[0] {
            "core" => match offer.kind {
                // `OfferManager::LoadOffers` (0x004A3D40) clears `offersLoaded = 0` before calling
                // `RegisterAddInSources` (0x0049AA90) -> `ApplyTextureQuality` (0x00498DC0), which guards on
                // `if (offersLoaded)`, and sets `offersLoaded = 1` only after; offer `core\textures\` folders
                // are never mounted.
                0 => Place::unused(base, Unused::Folder),
                1 | 2 => addin_core_place(rest, base, None, true, options),
                _ => Place::unused(base, Unused::Folder),
            },
            "module" => {
                let mut found = addin_module_place(rest, base, options);
                if found.unused == Unused::No
                    && (self.campaign.is_empty() || !offer.extends.eq_ignore_ascii_case(self.campaign))
                {
                    found.unused = Unused::Campaign;
                }
                found
            }
            folder if offer.kind == 0 && folder.eq_ignore_ascii_case(&offer.uid) => Place::active(base),
            _ => Place::unused(base, Unused::Folder),
        }
    }
}

/// `EclipseGame::SetTextureQuality` (0x00402E30) as the index places a file under `textures\`: mounted from the
/// selected quality's folder at `regular` and from its `patch_<quality>` folder at `patch`; any other folder unused.
fn texture_place(tail: &[&str], quality: &str, regular: i32, patch: i32) -> Place {
    if matches!(tail, [folder, _, ..] if folder.strip_prefix("patch_") == Some(quality)) {
        Place::active(patch)
    } else {
        Place::selected(regular, tail, quality, Unused::Textures)
    }
}

fn core_place(path: &[&str], options: &Options, base: Base) -> Place {
    if base == Base::Documents {
        return match path {
            ["patch", _, ..] => Place::active(20_005),
            ["locale", tail @ ..] => Place::selected(20_006, tail, &options.language, Unused::Language),
            ["data", _, ..] => Place::active(20_007),
            _ => Place::unused(0, Unused::Folder),
        };
    }
    if path.len() < 2 {
        return Place::unused(0, Unused::Folder);
    }
    match path[0] {
        "patch" => Place::active(100_000),
        "locale" => Place::selected(100_001, &path[1..], &options.language, Unused::Language),
        "env" => {
            if path.len() == 2 {
                Place::non_recursive(100_002)
            } else {
                Place::unused(100_007, Unused::Level)
            }
        }
        "textures" => texture_place(&path[1..], &options.textures, 100_003, 50_001),
        "data" => Place::active(100_005),
        "audio" if path[1] == "vo" => Place::selected(100_006, &path[2..], &options.voice, Unused::Language),
        "audio" if path.len() > 2 && path[1] == "sound" => Place::active(100_008),
        _ => Place::unused(0, Unused::Folder),
    }
}

// ModuleResourceManager::LoadModuleResources (0x005FCE80) mounts the writable root recursively.
fn campaign_place(path: &[&str], options: &Options, base: Base) -> Place {
    if base == Base::Documents {
        return match path {
            ["override", _, ..] => Place::active(20_000),
            ["patch", _, ..] => Place::active(20_001),
            ["locale", tail @ ..] => Place::selected(20_002, tail, &options.language, Unused::Language),
            ["toolset", _, ..] => Place::active(20_004),
            _ => Place::active(20_003),
        };
    }
    if path.len() < 2 {
        return Place::non_recursive(50_008);
    }
    match path[0] {
        "override" => Place::active(50_000),
        "patch" => Place::active(50_002),
        "locale" => Place::selected(50_003, &path[1..], &options.language, Unused::Language),
        "data" => Place::active(50_004),
        "toolset" => Place::active(50_005),
        "audio" if path[1] == "vo" => Place::selected(50_006, &path[2..], &options.voice, Unused::Language),
        "audio" if path.len() > 2 && path[1] == "sound" => Place::active(50_007),
        _ => Place::unused(50_008, Unused::Folder),
    }
}

fn package_place(path: &[&str], base: i32, options: &Options) -> Place {
    if path.len() < 2 {
        return Place::unused(base, Unused::Folder);
    }
    match path[0] {
        "override" => Place::active(base),
        "patch" => Place::active(base + 2),
        "locale" => Place::selected(base + 3, &path[1..], &options.language, Unused::Language),
        "env" => {
            if path.len() == 2 {
                Place::non_recursive(base + 4)
            } else {
                Place::unused(base + 4, Unused::Level)
            }
        }
        "textures" if path.len() > 2 => texture_place(&path[1..], &options.textures, base + 5, base + 1),
        "data" => Place::active(base + 6),
        "audio" if path[1] == "vo" => Place::selected(base + 7, &path[2..], &options.voice, Unused::Language),
        "audio" if path.len() > 2 && path[1] == "sound" => Place::active(base + 8),
        _ => Place::unused(base, Unused::Folder),
    }
}

/// Core subfolder mounts for Type 1/2 add-ins (`AddInsManager::ApplyChanges` 0x005F4610,
/// `AddInsManager::SetTextureQualitySources` 0x005EE270) and offers (`OfferManager::RegisterAddInSources` 0x0049AA90):
/// offers mount `core\` non-recursively while add-ins do not, and pass `textures = None` because
/// `OfferManager::LoadOffers` (0x004A3D40) clears `offersLoaded = 0` before `ApplyTextureQuality` (0x00498DC0).
fn addin_core_place(path: &[&str], base: i32, textures: Option<i32>, allow_root: bool, options: &Options) -> Place {
    if path.len() < 2 {
        return if allow_root {
            Place::non_recursive(base)
        } else {
            Place::unused(base, Unused::Folder)
        };
    }
    match path[0] {
        "data" | "env" => Place::active(base),
        "audio" if path.len() > 2 && path[1] == "sound" => Place::active(base - 1),
        "audio" if path[1] == "vo" => Place::selected(base - 2, &path[2..], &options.voice, Unused::Language),
        "textures" => match textures {
            Some(priority) => texture_place(&path[1..], &options.textures, priority, priority),
            None => Place::unused(base, Unused::Folder),
        },
        "locale" => Place::selected(base - 4, &path[1..], &options.language, Unused::Language),
        "patch" => Place::active(base - 5),
        "override" => Place::active(base - 6),
        _ => Place::unused(base, Unused::Folder),
    }
}

/// Module subfolder mounts for extending add-ins (`AddInsManager::MountResources` 0x005EF460) and offers
/// (`OfferManager::SetAddInModuleSources` 0x00499A30): `module\` is mounted non-recursively and `module\textures\` is
/// never mounted.
fn addin_module_place(path: &[&str], base: i32, options: &Options) -> Place {
    if path.len() < 2 {
        return Place::non_recursive(base);
    }
    match path[0] {
        "data" | "env" => Place::active(base),
        "audio" if path.len() > 2 && path[1] == "sound" => Place::active(base - 1),
        "audio" if path[1] == "vo" => Place::selected(base - 2, &path[2..], &options.voice, Unused::Language),
        "locale" => Place::selected(base - 4, &path[1..], &options.language, Unused::Language),
        "patch" => Place::active(base - 5),
        "override" => Place::active(base - 6),
        _ => Place::unused(base, Unused::Folder),
    }
}

fn is_other_language(name: &str, language: &str) -> bool {
    let Some(stem) = name.strip_suffix(".tlk") else {
        return false;
    };
    let stem = stem.strip_suffix("_f").unwrap_or(stem);
    let Some(underscore) = stem.rfind('_') else {
        return false;
    };
    let code = &stem[underscore + 1..];
    let bytes = code.as_bytes();
    let is_code = code == "pseudo"
        || (bytes.len() == 5
            && bytes[2] == b'-'
            && bytes[0].is_ascii_lowercase()
            && bytes[1].is_ascii_lowercase()
            && bytes[3].is_ascii_lowercase()
            && bytes[4].is_ascii_lowercase());
    is_code && code != language
}

#[test]
fn selected_folders_require_a_matching_name_and_a_descendant() {
    use Unused::{Folder, Language, No, Textures};

    let options = Options {
        voice: "fr-fr".into(),
        ..Options::default()
    };
    let check = |path: &str, expected: [Unused; 5]| {
        let parts: Vec<_> = path.split('/').collect();
        let places = [
            core_place(&parts, &options, Base::Game),
            campaign_place(&parts, &options, Base::Game),
            package_place(&parts, 100, &options),
            addin_core_place(&parts, 100, Some(97), false, &options),
            addin_module_place(&parts, 100, &options),
        ];
        assert_eq!(places.map(|p| p.unused), expected, "{path}");
        (places[2].priority, places[3].priority)
    };
    for (path, expected) in [
        ("locale", [Folder, No, Folder, Folder, No]),
        ("locale/en-us", [Language; 5]),
        ("locale/fr-fr/a", [Language; 5]),
        ("locale/en-us/a", [No; 5]),
        ("audio/vo", [Language; 5]),
        ("audio/vo/fr-fr", [Language; 5]),
        ("audio/vo/en-us/a", [Language; 5]),
        ("audio/vo/fr-fr/a", [No; 5]),
        ("textures/high", [Textures, Folder, Folder, Textures, Folder]),
        ("textures/medium/a", [Textures, Folder, Textures, Textures, Folder]),
        ("textures/patch_high", [Textures, Folder, Folder, Textures, Folder]),
    ] {
        check(path, expected);
    }
    assert_eq!(check("textures/high/a", [No, Folder, No, No, Folder]), (105, 97));
    assert_eq!(check("textures/patch_high/a", [No, Folder, No, No, Folder]), (101, 97));
    assert_eq!(
        check("textures/patch_low/a", [Textures, Folder, Textures, Textures, Folder]),
        (105, 97)
    );
    let offer_core_root = addin_core_place(&["icon.dds"], 100, None, true, &options);
    assert_eq!((offer_core_root.unused, offer_core_root.recursive), (No, false));
    assert_eq!(
        addin_core_place(&["textures", "high", "a"], 100, None, true, &options).unused,
        Folder
    );
}
