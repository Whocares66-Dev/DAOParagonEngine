use std::cmp::Ordering;
use std::collections::HashMap;

use super::addins::slots;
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
            let source = if copy.archive == LOOSE {
                copy.source
            } else {
                self.archives[copy.archive as usize].source
            };
            let place = placer.of(self, source, self.where_is(copy), &mut path);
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
        // Take resources out briefly so we can borrow `self` immutably while computing placements.
        let mut resources = std::mem::take(&mut self.resources);
        let placer = Placer::new(self);

        let mut path = String::new();
        let of_archive: Vec<_> = self
            .archives
            .iter()
            .map(|archive| placer.of(self, archive.source, &archive.path, &mut path))
            .collect();

        for (name, copies) in &mut resources {
            let other_lang = is_other_language(name, &self.options.language);
            for copy in &mut *copies {
                let place = if copy.archive == LOOSE {
                    placer.of(self, copy.source, self.where_is(copy), &mut path)
                } else {
                    of_archive[copy.archive as usize]
                };
                copy.priority = place.priority;
                copy.unused = if place.unused == Unused::No && other_lang {
                    Unused::Language
                } else {
                    place.unused
                };
            }

            // Equal copies keep their walk order, including duplicate entries in one archive.
            copies.sort_by(|a, b| compare_copies(self, a, b));
        }
        self.resources = resources;
    }
}

#[derive(Clone, Copy)]
struct Place {
    priority: i32,
    unused: Unused,
}

impl Place {
    const fn active(priority: i32) -> Self {
        Self {
            priority,
            unused: Unused::No,
        }
    }

    const fn unused(priority: i32, unused: Unused) -> Self {
        Self { priority, unused }
    }
}

pub(super) fn compare_copies(index: &InstallIndex, a: &CopyRecord, b: &CopyRecord) -> Ordering {
    (b.unused == Unused::No)
        .cmp(&(a.unused == Unused::No))
        .then_with(|| a.priority.cmp(&b.priority))
        .then_with(|| {
            let (a_kind, a_name) = sort_key(index, a);
            let (b_kind, b_name) = sort_key(index, b);
            a_kind.cmp(&b_kind).then_with(|| {
                let lower = |byte: u8| byte.to_ascii_lowercase();
                b_name.bytes().map(lower).cmp(a_name.bytes().map(lower))
            })
        })
}

fn sort_key<'a>(index: &'a InstallIndex, copy: &CopyRecord) -> (u8, &'a str) {
    let path = index.where_is(copy);
    if copy.archive == LOOSE {
        return (0, path.rsplit_once('/').map_or("", |(dir, _)| dir));
    }
    let kind = if extension(path).eq_ignore_ascii_case("rim") {
        2
    } else {
        3
    };
    (kind, path)
}

struct Placer<'a> {
    addin_slots: HashMap<String, i32>,
    offer_slots: HashMap<String, i32>,
    addin_folders: HashMap<&'a str, Base>,
    campaign: &'a str,
}

impl<'a> Placer<'a> {
    fn new(index: &'a InstallIndex) -> Self {
        let addin_slots = slots(&index.addins, true);
        let offer_slots = slots(&index.offers, false);
        let mut addin_folders: HashMap<&str, Base> = HashMap::new();
        for source in &index.sources {
            if source.kind == SourceKind::AddIn {
                let uid = source.uid.as_str();
                if !addin_folders.contains_key(uid) || source.base == Base::Documents {
                    addin_folders.insert(uid, source.base);
                }
            }
        }
        Self {
            addin_slots,
            offer_slots,
            addin_folders,
            campaign: &index.options.campaign,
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
            SourceKind::Offer => {
                return match self.offer_slots.get(&source.uid) {
                    Some(&slot) => Place::active(PRIO_OFFER_BASE - PRIO_ADDIN_STEP * slot),
                    None => Place::unused(PRIO_OFFER_BASE, Unused::Disabled),
                };
            }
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

        // Placement looks at up to four components, plus the leading core/module component of an add-in.
        let mut components = [""; 5];
        let mut count = 0;
        for (slot, part) in components.iter_mut().zip(path.split('/').filter(|s| !s.is_empty())) {
            *slot = part;
            count += 1;
        }
        let parts = &components[..count];
        let options = &index.options;

        match source.kind {
            SourceKind::Core => core_place(parts, options),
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
                let mut found = campaign_place(parts, options);
                if found.unused == Unused::No && !source.uid.eq_ignore_ascii_case(self.campaign) {
                    found.unused = Unused::Campaign;
                }
                found
            }
            SourceKind::AddIn => {
                let extends = source.addin.map_or("", |i| index.addins[i].extends.as_str());
                self.addin_copy(source, extends, parts, options)
            }
            SourceKind::Override | SourceKind::Plugin | SourceKind::Offer => unreachable!(),
        }
    }

    fn addin_copy(&self, source: &Source, extends: &str, parts: &[&str], options: &Options) -> Place {
        let uid = source.uid.as_str();
        let Some(&slot) = self.addin_slots.get(uid) else {
            return Place::unused(PRIO_ADDIN_BASE, Unused::Disabled);
        };
        let in_game = source.base == Base::Game;
        let base = PRIO_ADDIN_BASE - PRIO_ADDIN_STEP * slot + if in_game { PRIO_IN_GAME_FOLDER } else { 0 };
        if in_game && self.addin_folders.get(uid).copied() == Some(Base::Documents) {
            return Place::unused(base, Unused::Folder);
        }
        if parts.len() < 2 {
            return Place::active(base);
        }
        let rest = &parts[1..];
        if parts[0] == "core" {
            return addin_place(rest, base, options);
        }
        if parts[0] != "module" {
            return Place::unused(base, Unused::Folder);
        }
        if !self.campaign.is_empty() && uid.eq_ignore_ascii_case(self.campaign) && extends.is_empty() {
            return campaign_place(rest, options);
        }
        let mut found = addin_place(rest, base, options);
        if found.unused == Unused::No && (self.campaign.is_empty() || !extends.eq_ignore_ascii_case(self.campaign)) {
            found.unused = Unused::Campaign;
        }
        found
    }
}

fn core_place(path: &[&str], options: &Options) -> Place {
    if path.len() < 2 {
        return Place::unused(0, Unused::Folder);
    }
    match path[0] {
        "patch" => Place::active(100_000),
        "locale" => Place::unused(
            100_001,
            if path.len() > 2 && path[1] == options.language {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "env" => {
            if path.len() == 2 {
                Place::active(100_002)
            } else {
                Place::unused(100_007, Unused::Level)
            }
        }
        "textures" => Place::unused(
            100_003,
            if path.len() > 2 && path[1] == options.textures {
                Unused::No
            } else {
                Unused::Textures
            },
        ),
        "data" => {
            if path.len() == 2 && extension(path[1]) == "rim" {
                Place::active(100_004)
            } else {
                Place::active(100_005)
            }
        }
        "audio" if path[1] == "vo" => Place::unused(
            100_006,
            if path.len() > 3 && path[2] == options.voice {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "audio" if path[1] == "sound" => Place::active(100_008),
        _ => Place::unused(0, Unused::Folder),
    }
}

fn campaign_place(path: &[&str], options: &Options) -> Place {
    if path.len() < 2 {
        return Place::active(50_008);
    }
    match path[0] {
        "override" => Place::active(50_000),
        "patch" => Place::active(50_002),
        "locale" => Place::unused(
            50_003,
            if path.len() > 2 && path[1] == options.language {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "data" => Place::active(50_004),
        "toolset" => Place::active(50_005),
        "audio" if path[1] == "vo" => Place::unused(
            50_006,
            if path.len() > 3 && path[2] == options.voice {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "audio" if path[1] == "sound" => Place::active(50_007),
        "env" => Place::active(50_008),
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
        "locale" => Place::unused(
            base + 3,
            if path.len() > 2 && path[1] == options.language {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "env" => {
            if path.len() == 2 {
                Place::active(base + 4)
            } else {
                Place::unused(base + 4, Unused::Level)
            }
        }
        "textures" if path.len() > 2 => {
            if path[1].strip_prefix("patch_") == Some(options.textures.as_str()) {
                Place::active(base + 1)
            } else {
                Place::unused(
                    base + 5,
                    if path[1] == options.textures {
                        Unused::No
                    } else {
                        Unused::Textures
                    },
                )
            }
        }
        "data" => Place::active(base + 6),
        "audio" if path[1] == "vo" => Place::unused(
            base + 7,
            if path.len() > 3 && path[2] == options.voice {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "audio" if path[1] == "sound" => Place::active(base + 8),
        _ => Place::unused(base, Unused::Folder),
    }
}

fn addin_place(path: &[&str], base: i32, options: &Options) -> Place {
    if path.len() < 2 {
        return Place::active(base);
    }
    match path[0] {
        "data" | "env" => Place::active(base),
        "audio" if path[1] == "sound" => Place::active(base - 1),
        "audio" if path[1] == "vo" => Place::unused(
            base - 2,
            if path.len() > 3 && path[2] == options.voice {
                Unused::No
            } else {
                Unused::Language
            },
        ),
        "textures" => Place::unused(
            base - 3,
            if path.len() > 2 && path[1] == options.textures {
                Unused::No
            } else {
                Unused::Textures
            },
        ),
        "locale" => Place::unused(
            base - 4,
            if path.len() > 2 && path[1] == options.language {
                Unused::No
            } else {
                Unused::Language
            },
        ),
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
