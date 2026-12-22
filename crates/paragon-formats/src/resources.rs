//! Which copy of a resource the game takes: the resource manager's sources and their order.
//!
//! The game reads no file by path. It asks its resource manager for a name (`abi_base.gda`), and the manager walks
//! its sources, in its order, for the first that has one. A source is a folder, a `.rim` or an `.erf`, added with a
//! priority; a mod works by putting a file of the same name in a source that comes first. This module is that order
//! and that walk, as the exe has them. It opens no file: the caller (paragon-data) walks the disk, reads each
//! archive's directory ([`crate::erf`]) and adds each source with its entries' names and sizes.
//!
//! # The exe's rules
//!
//! - **The order of sources** (`ResMan::AddSource` 0x004C7EA0 and `IndexSourceByType` 0x004C7C50, by
//!   `ResourceSource::ComesBefore` 0x004E6660): ascending priority number, compared unsigned; then the kind's rank, a
//!   folder (0 or 1) before a RIM (2) before an ERF (3); then the name, the *later* name first, compared with case in
//!   the exe's form: `\` between its parts, a folder's ending in one. A source whose name an earlier one already has is
//!   not added again.
//! - **The walk** (`ResMan::FindResource` 0x004C5C80): the name in ASCII lower case; its last three characters choose
//!   the list of sources that hold that type; the first source in the list that has the name gives it.
//! - **An archive's entry of no bytes is not there** (`ResourceSource::Find` 0x004E6880): an ERF or RIM answers nothing
//!   for a name whose length is 0, and the walk goes on to the next source. A folder's `DirectorySource::Find`
//!   (0x004CF010) has no such test: an empty file in an override folder shadows the copies after it.
//! - **A loose file's name must be a resource name** (`DirectorySource::Add` 0x004D01E0 asks `IsValidResourceName`
//!   0x004C55F0 first): characters of `A-Z a-z 0-9 _ - ( )`, space or dot, the last dot at index 1 or later with at
//!   most three characters after it. A file of another name is in no folder's index. The exe takes at most 32
//!   characters. Paragon has no limit, here or where a file or a script names a resource: an intentional improvement
//!   ([`is_valid_resource_name`], `docs/DIFFERENCES.md`).
//! - **A listing** (`ResMan::ListNames` 0x004C56B0 with `ResourceSource::ListNames` 0x004E6A90): the sources in their
//!   order, each giving its names of the type that no earlier source gave; a source whose name contains the exclusion
//!   text is passed over. A resource of no bytes is listed: only the walk for one name tests the length.
//!
//! DAOLib's index differs from the exe on three of these (it counts an empty archive entry, indexes any loose file
//! name, and compares source names without case); this module follows the exe.
//!
//! # From an install to sources (the caller's part)
//!
//! What follows is DAOLib's reading (`Install.cpp` and its `dev/FILES.md`, from the exe's loader and from play), for
//! the caller that walks the disk. Every folder that holds loose files is a source of its own, named by its path; so
//! is every `.rim` and every `.erf` (a folder's scan passes them over as files). A source's priority is its place's:
//!
//! | place | priority |
//! |---|---|
//! | the player's override, `<documents>\packages\core\override` | 0 |
//! | the install's override, `<game>\packages\core\override` | 1 |
//! | an add-in's folders, the i-th the game takes: a base of 9000 - 7i from Documents, 10000 more from the game's folder; data and env at the base, sound -1, voice -2, textures -3, locale -4, patch -5, override -6 | 9000 - 7i ... |
//! | the loaded campaign, `<game>\modules\<name>`: override, patch, locale, data, toolset, voice, sound, its own folder and env | 50000, 50002, 50003, 50004, 50005, 50006, 50007, 50008 |
//! | a package the campaign's `.cif` lists, the i-th: a base of 70000 + 100i; override 0, the textures' patch 1, patch 2, locale 3, env 4, textures 5, data 6, voice 7, sound 8 | 70000 + 100i ... |
//! | the core, `<game>\packages\core`: patch, locale, env's own files, textures, data's own `.rim` files, data, voice, a level's `env\<level>\` (only while that level is loaded), sound | 100000, 100001, 100002, 100003, 100004, 100005, 100006, 100007, 100008 |
//! | an offer's folders, the i-th | 200000 - 7i |
//!
//! Of the locale, voice and texture folders only the one of the game's language, voice language and texture quality
//! is a source at all; a level's own files are sources only while the level is loaded.

use std::collections::{HashMap, HashSet};

/// What a source is, which decides its rank among sources of one priority (each source's slot 8, `GetSortRank`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folder of loose files (`DirectorySource`, rank 0).
    Folder,
    /// A folder whose `DirectorySource` has its word at +0xC0 set (rank 1, `GetSortRank` 0x004CF1B0). What sets it is
    /// inferred, open on #169; the caller that knows gives it.
    FolderRanked,
    /// A `.rim` archive (`RIMSource`, rank 2).
    Rim,
    /// An `.erf` archive (`ErfSource`, rank 3).
    Erf,
}

impl Kind {
    fn rank(self) -> u8 {
        match self {
            Self::Folder => 0,
            Self::FolderRanked => 1,
            Self::Rim => 2,
            Self::Erf => 3,
        }
    }

    fn is_folder(self) -> bool {
        matches!(self, Self::Folder | Self::FolderRanked)
    }
}

/// `ResourceSource::ComesBefore` (0x004E6660) in list order. A greater result puts the first source later.
/// ECString compares the UTF-16 names (0x00414600), in reverse order for a priority and rank tie. The names are
/// compared in the exe's form ([`exe_name`]), so a caller may give its paths with either separator and a folder's
/// with or without the closing one.
pub fn source_order(a: (u32, Kind, &str), b: (u32, Kind, &str)) -> std::cmp::Ordering {
    (a.0, a.1.rank())
        .cmp(&(b.0, b.1.rank()))
        .then_with(|| exe_name(b.2, b.1).cmp(exe_name(a.2, a.1)))
}

/// A source's name as the exe holds it, in UTF-16: `\` between its parts, and a folder's ending in one (every folder
/// source is added by a name that closes with `\`: `DirectorySource::Scan` 0x004CF690 adds each child folder as
/// `name + child + "\"`). An empty name stays empty.
fn exe_name(name: &str, kind: Kind) -> impl Iterator<Item = u16> + '_ {
    let separator = u16::from(b'\\');
    let closed = name.is_empty() || name.ends_with(['/', '\\']);
    name.encode_utf16()
        .map(move |unit| if unit == u16::from(b'/') { separator } else { unit })
        .chain((kind.is_folder() && !closed).then_some(separator))
}

/// One resource of a source, as the caller found it: an archive's entry or a folder's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    /// Its name with its extension, in any case.
    pub name: String,
    /// How many bytes it is.
    pub size: u64,
}

/// A source the caller adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// Its name as the game gives it to the manager: its path, with either separator. Compared with case.
    pub name: String,
    pub kind: Kind,
    /// Its priority number: the lower comes first.
    pub priority: u32,
    /// Its resources, in the archive's order or as the folder was listed.
    pub resources: Vec<Resource>,
}

/// Where the walk found a name: the source's place among those added ([`Index::source`]) and the resource's place in
/// that source's `resources`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub source: usize,
    pub resource: usize,
}

/// The most characters after a name's last dot.
const LONGEST_EXTENSION: usize = 3;
/// How many of a lowered name's last characters are its type (`lowered.Right(3)`, 0x004C5C80).
const TYPE_CHARACTERS: usize = 3;

/// `ECResMan::IsValidResourceName` (0x004C55F0) as a folder's scan asks it (its second argument false): whether a
/// loose file's name is one the manager indexes.
///
/// INTENTIONAL IMPROVEMENT OVER VANILLA (documented in `docs/DIFFERENCES.md` — do not revert for vanilla parity): a
/// name may have any length. The exe refuses one over 32 characters (0x004C5604), which hides a mod's file without a
/// word.
pub fn is_valid_resource_name(name: &str) -> bool {
    let length = name.chars().count();
    let mut last_dot = None;
    for (i, c) in name.chars().enumerate() {
        if c == '.' {
            last_dot = Some(i);
        } else if !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ' ')) {
            return false;
        }
    }
    // `lastDot >= 1 && length - lastDot <= 4`: a dot not at the start, and at most three characters after the last.
    last_dot.is_some_and(|dot| dot >= 1 && length - dot <= LONGEST_EXTENSION + 1)
}

/// A name's type: its last three characters in ASCII lower case, the whole name where it is shorter.
fn type_of(lowered: &str) -> &str {
    let start = lowered
        .char_indices()
        .rev()
        .nth(TYPE_CHARACTERS - 1)
        .map_or(0, |(at, _)| at);
    &lowered[start..]
}

/// A source as the index keeps it.
#[derive(Debug)]
struct Held {
    source: Source,
    /// Its indexed resources by name in ASCII lower case, each with its place in `source.resources`; of two of one
    /// name the first. (Inferred: which of two the exe's map keeps was not read; no archive of the game's has two.)
    by_name: HashMap<String, usize>,
}

/// The resource manager's sources, in its order.
#[derive(Debug, Default)]
pub struct Index {
    /// The sources in the order they were added: a [`Found::source`] is a place here.
    sources: Vec<Held>,
    /// The manager's whole list (`sourceList`): places in `sources`, in the manager's order.
    order: Vec<usize>,
    /// The manager's lists by type (`typeMap`): for a type, the sources that hold it, in the manager's order.
    by_type: HashMap<String, Vec<usize>>,
}

impl Index {
    pub fn new() -> Self {
        Self::default()
    }

    /// Where a new source goes in a list kept in the manager's order: before the first that sorts after it, else at
    /// the end; none where the list already has a source of its name.
    fn place_in(&self, list: &[usize], new: &Source) -> Option<usize> {
        for (at, &held) in list.iter().enumerate() {
            let held = &self.sources[held].source;
            if held.name == new.name {
                return None;
            }
            if source_order(
                (held.priority, held.kind, &held.name),
                (new.priority, new.kind, &new.name),
            )
            .is_gt()
            {
                return Some(at);
            }
        }
        Some(list.len())
    }

    /// Adds a source (`ResMan::AddSource` 0x004C7EA0): it takes its place in the manager's order, and in the list of
    /// each type it holds (`IndexSourceByType` 0x004C7C50). A folder indexes only the files whose names are resource
    /// names ([`is_valid_resource_name`]). Answers the source's place for [`Index::source`], or none where a source of
    /// the same name was added before, which stands.
    ///
    /// Inferred: that the types a source is listed under are its resources' own (the exe keeps a list of types on the
    /// source, filled where the source is opened, whose reading is open on #169).
    pub fn add(&mut self, source: Source) -> Option<usize> {
        let at = self.place_in(&self.order, &source)?;
        let place = self.sources.len();
        let mut by_name = HashMap::new();
        let mut types: Vec<String> = Vec::new();
        for (i, resource) in source.resources.iter().enumerate() {
            if source.kind.is_folder() && !is_valid_resource_name(&resource.name) {
                continue;
            }
            let lowered = resource.name.to_ascii_lowercase();
            let kind = type_of(&lowered);
            if !types.iter().any(|t| t == kind) {
                types.push(kind.to_owned());
            }
            by_name.entry(lowered).or_insert(i);
        }
        self.order.insert(at, place);
        for kind in types {
            let list = self.by_type.get(&kind).map_or(&[][..], Vec::as_slice);
            // A source of this name cannot be in a type's list where it is not in the whole list.
            let at = self.place_in(list, &source).unwrap_or(list.len());
            self.by_type.entry(kind).or_default().insert(at, place);
        }
        self.sources.push(Held { source, by_name });
        Some(place)
    }

    /// A source by the place [`Index::add`] answered.
    pub fn source(&self, place: usize) -> Option<&Source> {
        self.sources.get(place).map(|held| &held.source)
    }

    /// The sources' places in the manager's order, the first the one it asks first.
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// The copy of a name the game takes (`ResMan::FindResource` 0x004C5C80): the first source of the name's type, in
    /// the manager's order, that has the name with any bytes (`ResourceSource::Find` 0x004E6880).
    pub fn find(&self, name: &str) -> Option<Found> {
        let lowered = name.to_ascii_lowercase();
        self.by_type
            .get(type_of(&lowered))?
            .iter()
            .find_map(|&place| self.found_in(place, &lowered))
    }

    /// Every copy of a name the walk could take, in the manager's order: the first is [`Index::find`]'s.
    pub fn copies(&self, name: &str) -> Vec<Found> {
        let lowered = name.to_ascii_lowercase();
        self.by_type.get(type_of(&lowered)).map_or_default(|list| {
            list.iter()
                .filter_map(|&place| self.found_in(place, &lowered))
                .collect()
        })
    }

    /// `Find` of one source: a folder's (`DirectorySource::Find` 0x004CF010) takes a file of any length, an archive's
    /// (`ResourceSource::Find` 0x004E6880) no entry of zero bytes.
    fn found_in(&self, place: usize, lowered: &str) -> Option<Found> {
        let held = &self.sources[place];
        let &resource = held.by_name.get(lowered)?;
        (held.source.kind.is_folder() || held.source.resources[resource].size != 0).then_some(Found {
            source: place,
            resource,
        })
    }

    /// The names of a type the manager lists (`ResMan::ListNames` 0x004C56B0), in ASCII lower case, each with the
    /// source that gave it: the sources in the manager's order, each giving its names that end in a dot and
    /// `extension` (with or without its dot, any case) and that no earlier source gave, a source's own in the order of
    /// their names. A source whose name contains `exclude` (with case; none for an empty text) is passed over.
    ///
    /// Inferred: a source's own names in ascending order (the exe walks the source's map; DAOLib saw this order in
    /// play).
    pub fn list(&self, extension: &str, exclude: &str) -> Vec<(String, Found)> {
        let mut suffix = extension.to_ascii_lowercase();
        if !suffix.is_empty() && !suffix.starts_with('.') {
            suffix.insert(0, '.');
        }
        let mut given: HashSet<&str> = HashSet::new();
        let mut out = Vec::new();
        for &place in &self.order {
            let held = &self.sources[place];
            if !exclude.is_empty() && held.source.name.contains(exclude) {
                continue;
            }
            let mut own: Vec<(&str, usize)> = held
                .by_name
                .iter()
                .filter(|(name, _)| name.ends_with(&suffix) && !given.contains(name.as_str()))
                .map(|(name, &resource)| (name.as_str(), resource))
                .collect();
            own.sort_unstable();
            for (name, resource) in own {
                given.insert(name);
                out.push((
                    name.to_owned(),
                    Found {
                        source: place,
                        resource,
                    },
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(name: &str, kind: Kind, priority: u32, files: &[(&str, u64)]) -> Source {
        Source {
            name: name.to_owned(),
            kind,
            priority,
            resources: files
                .iter()
                .map(|&(name, size)| Resource {
                    name: name.to_owned(),
                    size,
                })
                .collect(),
        }
    }

    /// The name of the source a walk for `name` takes.
    fn taken<'a>(index: &'a Index, name: &str) -> Option<&'a str> {
        let found = index.find(name)?;
        index.source(found.source).map(|s| s.name.as_str())
    }

    /// While two sources hold a name, the manager shall take the copy of the source with the lower priority number,
    /// whichever was added first.
    #[test]
    fn the_lower_priority_number_is_taken_whichever_was_added_first() {
        for flipped in [false, true] {
            let mut index = Index::new();
            let mut both = vec![
                source("core/data/2da.erf", Kind::Erf, 100_005, &[("abi_base.gda", 10)]),
                source("override", Kind::Folder, 1, &[("abi_base.gda", 12)]),
            ];
            if flipped {
                both.reverse();
            }
            for s in both {
                index.add(s);
            }
            assert_eq!(taken(&index, "ABI_Base.GDA"), Some("override"), "flipped {flipped}");
        }
    }

    /// Of sources of one priority, a folder shall come before a RIM and a RIM before an ERF; and of sources of one
    /// priority and kind, the one whose name is later shall come first.
    #[test]
    fn of_one_priority_a_folder_then_a_rim_then_an_erf_then_the_later_name() {
        let mut index = Index::new();
        let erf = index.add(source("data/a.erf", Kind::Erf, 5, &[("x.gda", 1)]));
        let later = index.add(source("data/b.erf", Kind::Erf, 5, &[("x.gda", 1)]));
        let rim = index.add(source("data/z.rim", Kind::Rim, 5, &[("x.gda", 1)]));
        let ranked = index.add(source("data/ranked", Kind::FolderRanked, 5, &[("x.gda", 1)]));
        let folder = index.add(source("data", Kind::Folder, 5, &[("x.gda", 1)]));
        let order: Vec<Option<usize>> = index.order().iter().map(|&p| Some(p)).collect();
        assert_eq!(order, [folder, ranked, rim, later, erf]);
        assert_eq!(taken(&index, "x.gda"), Some("data"));
        let copies: Vec<usize> = index.copies("x.gda").iter().map(|f| f.source).collect();
        assert_eq!(copies, index.order());
    }

    /// Source names shall be compared as given, with case: of `data/B.erf` and `data/a.erf` at one priority the
    /// second is the later name and comes first, where a compare without case would put the first before it.
    #[test]
    fn source_names_are_compared_with_case() {
        let mut index = Index::new();
        index.add(source("data/B.erf", Kind::Erf, 5, &[("x.gda", 1)]));
        index.add(source("data/a.erf", Kind::Erf, 5, &[("x.gda", 1)]));
        assert_eq!(taken(&index, "x.gda"), Some("data/a.erf"));
    }

    /// Source names shall be compared as the exe holds them, `\` between their parts and a folder's closed by one,
    /// whichever separator the caller's paths use (`ResourceSource::ComesBefore` 0x004E6660 over the names
    /// `DirectorySource::Scan` 0x004CF690 builds). So of the folders `core/a` and `core/a-b` the first is the later
    /// name (`\` sorts after `-`), where the names as given would put the second later; and of `core/a/b` and
    /// `core/a0` the first is (`\` sorts after `0`, `/` before it). An archive's name gets no closing separator.
    #[test]
    fn source_names_are_compared_in_the_exes_form() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        let folder = |name| (5, Kind::FolderRanked, name);
        assert_eq!(source_order(folder("core/a"), folder("core/a-b")), Less);
        assert_eq!(source_order(folder("core/a/b"), folder("core/a0")), Less);
        assert_eq!(source_order(folder("core/a"), folder("core\\a\\")), Equal);
        assert_eq!(source_order(folder("core/a/"), folder("core\\a")), Equal);
        assert_eq!(source_order(folder(""), folder("a")), Greater);
        let erf = |name| (5, Kind::Erf, name);
        assert_eq!(source_order(erf("core/a"), erf("core/a-b")), Greater);
        assert_eq!(source_order(erf("core/a/b.erf"), erf("core\\a\\b.erf")), Equal);

        let mut index = Index::new();
        index.add(source("core/a-b", Kind::Folder, 5, &[("x.gda", 1)]));
        index.add(source("core/a", Kind::Folder, 5, &[("x.gda", 1)]));
        assert_eq!(taken(&index, "x.gda"), Some("core/a"));
    }

    /// Where an archive's copy of a name has no bytes, the manager shall pass it over and take the next source's copy
    /// (`ResourceSource::Find` 0x004E6880), and where no other source has the name, find nothing; a folder's empty
    /// file is found (`DirectorySource::Find` 0x004CF010).
    #[test]
    fn a_copy_of_no_bytes_shadows_nothing() {
        let mut index = Index::new();
        index.add(source(
            "override/patch.erf",
            Kind::Erf,
            1,
            &[("abi_base.gda", 0), ("gone.gda", 0)],
        ));
        index.add(source("loose", Kind::Folder, 2, &[("empty.gda", 0)]));
        index.add(source(
            "core/data/2da.erf",
            Kind::Erf,
            100_005,
            &[("abi_base.gda", 10), ("empty.gda", 4)],
        ));
        assert_eq!(taken(&index, "abi_base.gda"), Some("core/data/2da.erf"));
        assert_eq!(index.find("gone.gda"), None);
        assert_eq!(taken(&index, "empty.gda"), Some("loose"));
    }

    /// A folder shall index only the files whose names are resource names: of any length, of letters, digits,
    /// underscore, hyphen, parentheses, space and dot, the last dot not first and with at most three characters after
    /// it. An archive's entries are indexed whatever their names.
    #[test]
    fn a_folder_indexes_only_resource_names() {
        // Intentional improvement over vanilla's 32 characters (`docs/DIFFERENCES.md`).
        let past_the_exes_limit = "a".repeat(200) + ".gda";
        for (name, valid) in [
            ("abi_base.gda", true),
            ("a.b", true),
            ("My File (2)-x.dds", true),
            ("two.dots.gda", true),
            (past_the_exes_limit.as_str(), true),
            ("", false),
            ("noextension", false),
            (".gda", false),
            ("notes.json", false),
            ("a+b.gda", false),
            ("caf\u{e9}.gda", false),
            ("trailing.", true),
        ] {
            assert_eq!(is_valid_resource_name(name), valid, "{name:?}");
        }
        let mut index = Index::new();
        index.add(source(
            "override",
            Kind::Folder,
            1,
            &[("notes.json", 5), ("a+b.gda", 5)],
        ));
        index.add(source("mod.erf", Kind::Erf, 2, &[("a+b.gda", 7)]));
        assert_eq!(index.find("notes.json"), None);
        assert_eq!(taken(&index, "a+b.gda"), Some("mod.erf"));
    }

    /// A source whose name an added source already has shall not be added again: the first stands with its resources.
    #[test]
    fn a_source_of_a_name_already_added_is_not_added_again() {
        let mut index = Index::new();
        assert_eq!(index.add(source("override", Kind::Folder, 1, &[("a.gda", 1)])), Some(0));
        assert_eq!(index.add(source("override", Kind::Folder, 0, &[("b.gda", 1)])), None);
        assert_eq!(index.order(), [0]);
        assert_eq!(index.find("b.gda"), None);
    }

    /// A listing of a type shall give each name once, from the first source in the manager's order that has it, a
    /// copy of no bytes included; and shall pass over every source whose name contains the exclusion text.
    #[test]
    fn a_listing_gives_each_name_from_its_first_source_and_passes_over_excluded_sources() {
        let mut index = Index::new();
        index.add(source("ENV:tables", Kind::Folder, 1, &[("b.gda", 4), ("z.gda", 4)]));
        index.add(source(
            "core/2da.erf",
            Kind::Erf,
            9,
            &[("b.gda", 8), ("A.GDA", 8), ("empty.gda", 0), ("x.tlk", 3)],
        ));
        let named = |exclude: &str| -> Vec<(String, String)> {
            index
                .list("GDA", exclude)
                .into_iter()
                .map(|(name, found)| (name, index.source(found.source).expect("a source").name.clone()))
                .collect()
        };
        let pair = |name: &str, source: &str| (name.to_owned(), source.to_owned());
        assert_eq!(
            named(""),
            [
                pair("b.gda", "ENV:tables"),
                pair("z.gda", "ENV:tables"),
                pair("a.gda", "core/2da.erf"),
                pair("empty.gda", "core/2da.erf"),
            ]
        );
        assert_eq!(
            named("ENV:"),
            [
                pair("a.gda", "core/2da.erf"),
                pair("b.gda", "core/2da.erf"),
                pair("empty.gda", "core/2da.erf"),
            ]
        );
        assert_eq!(index.list(".tlk", "").len(), 1);
    }

    /// A name's type shall be its last three characters, so a name is found among the sources that hold names ending
    /// the same way and a name shorter than three characters is its own type.
    #[test]
    fn a_names_type_is_its_last_three_characters() {
        assert_eq!(type_of("abi_base.gda"), "gda");
        assert_eq!(type_of("a.fx"), ".fx");
        assert_eq!(type_of("ab"), "ab");
        assert_eq!(type_of(""), "");
    }

    #[test]
    fn audit_save_empty_loose_resource_shadows_archive() {
        // ResMan::FindResource 0x004C5C80 dispatches to DirectorySource::Find
        // 0x004CF010 for folders. Only ResourceSource::Find 0x004E6880 rejects zero length.
        let mut index = Index::new();
        index.add(source("override", Kind::Folder, 1, &[("rules.gda", 0)]));
        index.add(source("core.erf", Kind::Erf, 100_005, &[("rules.gda", 4)]));
        assert_eq!(taken(&index, "rules.gda"), Some("override"));
    }
}
