//! DirectorySource::Scan (0x004CF690) registers a RIM by filename. Only a LoadRim request
//! (0x004C8550) exposes its contents. The install index also supports direct asset reads for
//! any level, so keep the possible on-demand loads as level copies behind the mounted sources.

use std::collections::{HashMap, HashSet};

use paragon_formats::gff4;
use paragon_formats::resources::{Kind, source_order};

use super::{InstallIndex, LOOSE, Place, Placer, Unused, extension};
use crate::install::campaign_file_name;

#[derive(Default)]
pub(super) struct Loads {
    scripts: HashSet<String>,
    levels: HashSet<String>,
}

/// RIMTree::ReadFromStruct (0x00A59980) and Load (0x00A588F0): each node lists its own
/// archive stems, independent of the node tag and area resref.
fn read_tree(tree: gff4::Struct<'_>, levels: &mut HashSet<String>) {
    let mut stack = vec![tree];
    let mut seen = HashSet::new();
    while let Some(node) = stack.pop() {
        if !seen.insert(node.offset()) {
            continue;
        }
        levels.extend(
            node.strings(3291)
                .into_iter()
                .filter(|name| !name.is_empty())
                .map(|name| name.to_ascii_lowercase()),
        );
        stack.extend(node.structs(3292));
    }
}

impl Loads {
    pub(super) fn for_campaign(index: &mut InstallIndex) -> Self {
        let mut loads = Self::default();
        if index.options.campaign.is_empty()
            || !index
                .archives
                .iter()
                .any(|a| extension(&a.path).eq_ignore_ascii_case("rim"))
        {
            return loads;
        }

        // CClientExoApp::LoadModuleResources (0x005D5080), AddInsManager::MountResources
        // (0x005EF460), CCModule::ReadRimTreesFromCifs (0x005FF100).
        loads
            .scripts
            .extend(["moduleglobal".to_owned(), "extradesignerscripts".to_owned()]);
        let campaign = campaign_file_name(&index.options.campaign);
        loads.scripts.insert(format!("{campaign}_dscripts"));
        for item in &index.addins {
            if item.enabled && item.module.eq_ignore_ascii_case(&index.options.campaign) {
                loads
                    .scripts
                    .insert(format!("{}_dscripts", campaign_file_name(&item.uid)));
            }
        }
        let mut cifs = vec![campaign];
        cifs.extend(index.module_cif_names(&index.addins, &index.options.campaign));
        for module in cifs {
            let cif = format!("{module}.cif");
            index.order_one(&cif);
            if let Ok(bytes) = index.read(&cif)
                && let Ok(file) = gff4::File::parse(&bytes)
                && let Some(tree) = file.root().and_then(|root| root.child(3290))
            {
                read_tree(tree, &mut loads.levels);
            }
        }
        // CCArea::LoadLayout (0x0067F290) and ChunkManager::LoadLayoutChunk (0x005C82C0)
        // can request a layout directly. An inactive module or the RIM itself cannot supply it.
        let placer = Placer::new(index);
        let mut path = String::new();
        for (name, copies) in &index.resources {
            if let Some(layout) = name.strip_suffix(".arl")
                && copies.iter().any(|copy| {
                    let file = index.where_is(copy);
                    if copy.archive != LOOSE && extension(file).eq_ignore_ascii_case("rim") {
                        return false;
                    }
                    let place = placer.of(index, copy.source, file, &mut path);
                    place.unused == Unused::No && (copy.archive == LOOSE || place.recursive)
                })
            {
                loads.levels.insert(layout.to_owned());
            }
        }
        loads
    }

    pub(super) fn mount(self, index: &InstallIndex, places: &mut [Place]) {
        // RegisterRim (0x004C7B00) chooses one directory per case-insensitive name, before
        // LoadRim applies a priority override. A losing archive cannot fill in missing entries.
        let mut registered = HashMap::<String, usize>::new();
        for (id, archive) in index.archives.iter().enumerate() {
            if !extension(&archive.path).eq_ignore_ascii_case("rim")
                || !matches!(places[id].unused, Unused::No | Unused::Level)
            {
                continue;
            }
            let name = archive.path.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
            let folder = |i: usize| {
                (
                    places[i].priority as u32,
                    Kind::FolderRanked,
                    index.archives[i].path.rsplit_once('/').map_or("", |(dir, _)| dir),
                )
            };
            let winner = registered.entry(name).or_insert(id);
            if source_order(folder(id), folder(*winner)).is_lt() {
                *winner = id;
            }
            places[id].unused = Unused::Unmounted;
        }
        for (name, id) in registered {
            let Some(stem) = name.strip_suffix(".rim") else {
                continue;
            };
            // RIMSource::FinishLoad (0x004CCBE0) requests the GPU companion. LoadRim
            // also tries that companion when there is no CPU archive.
            let base = stem.strip_suffix(".gpu").unwrap_or(stem);
            let priority = places[id].priority;
            places[id] = match base {
                // EclipseGame::LoadCoreRimFiles (0x00402100).
                "global" | "designerscripts" | "guiglobal" | "globalvfx" => Place::active(100_004),
                // CharGen::PreloadRims (0x007B1740).
                "chargen" => Place::unused(priority, Unused::Level),
                "chargentexturepack" if stem.ends_with(".gpu") => Place::unused(priority, Unused::Level),
                // FormPackage::AcquireForAbility and RimRefCount::Acquire (0x00706E70, 0x00706D50).
                "golemform" | "mouseform" | "burningform" | "spiritform" | "spiderform" | "bearform" | "summonbear"
                | "summonspider" | "summonwolf" => Place::unused(80, Unused::Level),
                _ if self.scripts.contains(base) => Place::active(priority),
                _ if self.level(base) => Place::unused(priority, Unused::Level),
                _ => continue,
            };
        }
    }

    // CRoom::Load (0x005D2F00) and CExteriorChunk::LoadDetailRim (0x005CC0D0):
    // layout_room or layout_x_y_detail, including negative tile coordinates.
    fn level(&self, stem: &str) -> bool {
        if self.levels.contains(stem) {
            return true;
        }
        let mut name = stem;
        for count in 1..=3 {
            let Some((before, number)) = name.rsplit_once('_') else {
                return false;
            };
            if number.parse::<i32>().is_err() {
                return false;
            }
            if count != 2 && self.levels.contains(before) {
                return true;
            }
            name = before;
        }
        false
    }
}
