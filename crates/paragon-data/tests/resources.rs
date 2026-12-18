//! paragon-formats' archive reader and resource index against DAOLib's, over the player's install: the core and the
//! campaign walked from the disk into sources (as DAOLib's `Install.cpp` places their folders), each name DAOLib's
//! index knows resolved through `paragon_formats::resources::Index`, its bytes read through `paragon_formats::erf`, and
//! compared with the bytes DAOLib reads for the same name. Skipped where there is no install (PARAGON_GAME names
//! another) or another campaign than the main one is set.
//!
//! The add-ins and offers are not walked (their archives are enciphered and their order needs AddIns.xml): DAOLib's
//! index is built over a profile whose AddIns.xml and offers.xml list none, so it has none of them mounted and takes
//! the core's or the campaign's copy first wherever there is one. A name neither the core nor the campaign has is counted and not compared.
//!
//! Where the two differ and DAOLib's copy has no bytes, the difference is the exe's rule this reader follows and
//! DAOLib does not (an archive's entry of no bytes is passed over, `ResourceSource::Find` 0x004E6880): counted, not
//! failed.

use paragon_assets::Index;
use paragon_formats::erf::{Directory, HEADER_SIZE_V22, read_header};
use paragon_formats::resources::{Index as Sources, Kind, Resource, Source};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The install's folder; none where the game is not installed.
fn game() -> Option<PathBuf> {
    let game = paragon_assets::game_install();
    game.join("bin_ship").exists().then_some(game)
}

/// Where a file's bytes are: a file of its own, or an entry's place in an archive.
enum Place {
    Loose(PathBuf),
    Entry(PathBuf, u64, u64),
}

/// The two tiers DAOLib's order has for what this test walks: the sources the game has whatever it is doing, and a
/// level's own files (`env\<level>\`), which it has only while that level is loaded and DAOLib puts after.
#[derive(Default)]
struct Tiers {
    always: Sources,
    always_places: Vec<Vec<Place>>,
    level: Sources,
    level_places: Vec<Vec<Place>>,
}

impl Tiers {
    fn add(&mut self, level: bool, source: Source, places: Vec<Place>) {
        let (index, kept) = if level {
            (&mut self.level, &mut self.level_places)
        } else {
            (&mut self.always, &mut self.always_places)
        };
        if index.add(source).is_some() {
            kept.push(places);
        }
    }

    /// The copy of a name the game takes, and its bytes' place.
    fn find(&self, name: &str) -> Option<&Place> {
        if let Some(found) = self.always.find(name) {
            return self.always_places.get(found.source)?.get(found.resource);
        }
        let found = self.level.find(name)?;
        self.level_places.get(found.source)?.get(found.resource)
    }
}

/// A core folder's priority as the game's loader places it (DAOLib `Install.cpp`, `CorePlace`), by a file's or an
/// archive's path under `packages\core` in lower case; with whether it is a level's own; none for a folder the game
/// takes no files from (another language's, another texture quality's).
fn core_place(path: &[&str], language: &str, voice: &str, textures: &str) -> Option<(u32, bool)> {
    if path.len() < 2 {
        return None;
    }
    match path[0] {
        "override" => Some((1, false)),
        "patch" => Some((100_000, false)),
        "locale" => (path.len() > 2 && path[1] == language).then_some((100_001, false)),
        "env" if path.len() == 2 => Some((100_002, false)),
        "env" => Some((100_007, true)),
        "textures" => (path.len() > 2 && path[1] == textures).then_some((100_003, false)),
        "data" if path.len() == 2 && path[1].ends_with(".rim") => Some((100_004, false)),
        "data" => Some((100_005, false)),
        "audio" if path[1] == "vo" => (path.len() > 3 && path[2] == voice).then_some((100_006, false)),
        "audio" if path[1] == "sound" => Some((100_008, false)),
        _ => None,
    }
}

/// The loaded campaign's folders likewise (`CampaignPlace`), by a path under `modules\<campaign>`.
fn campaign_place(path: &[&str], language: &str, voice: &str) -> Option<(u32, bool)> {
    if path.len() < 2 {
        return Some((50_008, false));
    }
    let priority = match path[0] {
        "override" => 50_000,
        "patch" => 50_002,
        "locale" => return (path.len() > 2 && path[1] == language).then_some((50_003, false)),
        "data" => 50_004,
        "toolset" => 50_005,
        "audio" if path[1] == "vo" => return (path.len() > 3 && path[2] == voice).then_some((50_006, false)),
        "audio" if path[1] == "sound" => 50_007,
        "env" => 50_008,
        _ => return None,
    };
    Some((priority, false))
}

/// Every file under a folder, with its path's parts below it.
fn walk(root: &Path, parts: &mut Vec<String>, out: &mut Vec<(Vec<String>, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        parts.push(name);
        if path.is_dir() {
            walk(&path, parts, out);
        } else {
            out.push((parts.clone(), path));
        }
        parts.pop();
    }
}

/// An archive's directory read from its file; none where the file is no archive this reader knows.
fn directory_of(path: &Path) -> Option<Directory> {
    let mut file = File::open(path).ok()?;
    let mut start = Vec::new();
    file.by_ref()
        .take(HEADER_SIZE_V22 as u64)
        .read_to_end(&mut start)
        .ok()?;
    let header = read_header(&start).ok()?;
    let whole = header.directory_size()?;
    // The first read took a 2.2 header's worth, which a small 2.0 archive's whole directory may be within.
    let more = whole.saturating_sub(start.len());
    file.by_ref().take(more as u64).read_to_end(&mut start).ok()?;
    Directory::read(&start).ok()
}

/// Whether a file is a talk table of another language than the active one (matches `Install.cpp::IsOtherLanguage`).
fn is_other_language_tlk(name: &str, language: &str) -> bool {
    let Some(stem) = name.strip_suffix(".tlk") else {
        return false;
    };
    let stem = stem.strip_suffix("_f").unwrap_or(stem);
    let Some((_, code)) = stem.rsplit_once('_') else {
        return false;
    };
    let b = code.as_bytes();
    let is_code = code == "pseudo"
        || (b.len() == 5
            && b[2] == b'-'
            && b[0].is_ascii_lowercase()
            && b[1].is_ascii_lowercase()
            && b[3].is_ascii_lowercase()
            && b[4].is_ascii_lowercase());
    is_code && code != language
}

/// The sources of one of the install's roots (`packages\core` or the campaign's folder), each folder that holds
/// loose files and each archive a source of its own, named by its path below the game's folder.
fn add_root(
    tiers: &mut Tiers,
    root: &Path,
    label: &str,
    language: &str,
    place: &dyn Fn(&[&str]) -> Option<(u32, bool)>,
) {
    let mut files = Vec::new();
    walk(root, &mut Vec::new(), &mut files);
    // The loose files of each folder, with the folder's priority and tier.
    let mut folders: BTreeMap<String, (u32, bool, Vec<Resource>, Vec<Place>)> = BTreeMap::new();
    for (parts, path) in files {
        let lowered: Vec<String> = parts.iter().map(|p| p.to_ascii_lowercase()).collect();
        let lowered: Vec<&str> = lowered.iter().map(String::as_str).collect();
        let Some((priority, level)) = place(&lowered) else {
            continue;
        };
        let file_name = parts.last().expect("a file has a name").clone();
        if is_other_language_tlk(&file_name.to_ascii_lowercase(), language) {
            continue;
        }
        let extension = lowered.last().and_then(|n| n.rsplit_once('.')).map_or("", |(_, e)| e);
        if extension == "erf" || extension == "rim" {
            let Some(directory) = directory_of(&path) else { continue };
            let kind = if extension == "rim" { Kind::Rim } else { Kind::Erf };
            let resources = directory
                .entries
                .iter()
                .map(|e| Resource {
                    name: e.name.clone(),
                    size: u64::from(e.size),
                })
                .collect();
            let places = directory
                .entries
                .iter()
                .map(|e| Place::Entry(path.clone(), e.range().start, u64::from(e.size)))
                .collect();
            let name = format!("{label}/{}", parts.join("/"));
            tiers.add(
                level,
                Source {
                    name,
                    kind,
                    priority,
                    resources,
                },
                places,
            );
            continue;
        }
        let folder = format!("{label}/{}", parts[..parts.len() - 1].join("/"));
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        let held = folders
            .entry(folder)
            .or_insert_with(|| (priority, level, Vec::new(), Vec::new()));
        held.2.push(Resource { name: file_name, size });
        held.3.push(Place::Loose(path));
    }
    for (name, (priority, level, resources, places)) in folders {
        tiers.add(
            level,
            Source {
                name,
                kind: Kind::Folder,
                priority,
                resources,
            },
            places,
        );
    }
}

/// The bytes at a place.
fn read(place: &Place) -> std::io::Result<Vec<u8>> {
    match place {
        Place::Loose(path) => std::fs::read(path),
        Place::Entry(path, offset, size) => {
            let mut file = File::open(path)?;
            file.seek(SeekFrom::Start(*offset))?;
            let mut bytes = Vec::new();
            file.take(*size).read_to_end(&mut bytes)?;
            if bytes.len() as u64 == *size {
                Ok(bytes)
            } else {
                Err(std::io::Error::other("an entry cut short"))
            }
        }
    }
}

/// Compares the names `chosen` keeps of DAOLib's index: for each that the core or the campaign has, the bytes this
/// crate's index and reader give against the bytes DAOLib reads.
fn compare(sample: &str, chosen: impl Fn(usize, &str) -> bool) {
    let Some(game) = game() else { return };
    if paragon_assets::campaign() != "Single Player" {
        return;
    }
    let (language, voice, textures) = (
        paragon_assets::language(),
        paragon_assets::voice(),
        paragon_assets::texture_folder(),
    );
    let mut tiers = Tiers::default();
    add_root(
        &mut tiers,
        &game.join("packages").join("core"),
        "packages/core",
        &language,
        &|path: &[&str]| core_place(path, &language, &voice, textures),
    );
    add_root(
        &mut tiers,
        &game.join("modules").join("single player"),
        "modules/single player",
        &language,
        &|path: &[&str]| campaign_place(path, &language, &voice),
    );
    // A profile whose AddIns.xml and offers.xml list nothing, so neither side mounts an add-in or offer (with no
    // profile at all the index would read the install's userdocs lists, Paragon's improvement over the exe).
    let documents = std::env::temp_dir().join(format!("paragon-resources-profile-{sample}-{}", std::process::id()));
    std::fs::create_dir_all(documents.join("Settings")).unwrap();
    std::fs::write(documents.join("Settings/AddIns.xml"), b"<AddInsList/>").unwrap();
    std::fs::write(documents.join("Settings/offers.xml"), b"<OfferList/>").unwrap();
    let cache = std::env::temp_dir().join("paragon-index");
    let oracle = Index::build(&game, Some(&documents), Some(&cache)).expect("index");
    std::fs::remove_dir_all(&documents).unwrap();

    let (mut same, mut elsewhere, mut empty_passed_over) = (0usize, 0usize, 0usize);
    let mut differing: Vec<String> = Vec::new();
    for (at, name) in oracle.names().enumerate() {
        if !chosen(at, &name) {
            continue;
        }
        let Some(place) = tiers.find(&name) else {
            elsewhere += 1;
            continue;
        };
        let mine = read(place).unwrap_or_else(|e| panic!("{name}: this reader's copy cannot be read: {e}"));
        // DAOLib's own plugins' override folders are not walked here: its read with them passed over.
        match oracle.read_shipped(&name) {
            Ok(theirs) if theirs == mine => same += 1,
            Ok(theirs) if theirs.is_empty() => empty_passed_over += 1,
            Ok(theirs) => differing.push(format!("{name}: {} bytes here, {} by DAOLib", mine.len(), theirs.len())),
            Err(e) => differing.push(format!("{name}: DAOLib cannot read its copy ({e:?})")),
        }
    }
    eprintln!(
        "resources: {same} the same, {empty_passed_over} where DAOLib takes an empty copy the game passes over, \
         {elsewhere} in neither the core nor the campaign"
    );
    assert!(same > 0, "nothing was compared");
    assert!(
        differing.is_empty(),
        "{} names resolve to other bytes than DAOLib's, the first: {}",
        differing.len(),
        differing[0]
    );
}

/// Every data table and plot file of the install, and every 61st other name, shall resolve through this crate's
/// index and archive reader to the bytes DAOLib reads for it.
#[test]
fn a_sample_of_the_installs_names_resolves_to_the_bytes_daolib_reads() {
    compare("sample", |at, name| {
        at % 61 == 0 || name.ends_with(".gda") || name.ends_with(".plo")
    });
}

/// Every name of the install shall resolve to the bytes DAOLib reads for it. Reads the whole install twice.
#[test]
#[ignore = "reads every resource of the install through both readers: minutes"]
fn every_name_of_the_install_resolves_to_the_bytes_daolib_reads() {
    compare("all", |_, _| true);
}
