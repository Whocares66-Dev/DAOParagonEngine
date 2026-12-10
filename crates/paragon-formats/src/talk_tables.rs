//! The talk tables the game searches for a string id: one list of tables, in the order they were loaded and then
//! reordered by the hero's gender, an id answered from the first table that holds it.
//!
//! Sources: the exe's `CTlkTable` (DAODecomp `src/Resources/CTlkTable.cpp`), which this follows, each rule named where
//! it is used; DAOLib's reading (`TalkTables.cpp` at daa5266, from the exe and from play), for which names are loaded
//! when (below). This module opens no file: the caller says which resources there are and opens a table
//! ([`crate::tlk::Table::parse`] over the copy the game takes).
//!
//! # When a name is loaded (the caller's part)
//!
//! As DAOLib read the loader's callers: `Core` at start; each enabled add-in's `<uid>_c` as the add-ins are enabled,
//! then each offer's; as a campaign loads, each package its `.cif` lists, each add-in's and offer's `<uid>` that
//! extends the campaign, and last the campaign's own name. Leaving the campaign unloads its tables by name
//! ([`TalkTables::unload`]). The hero's gender is set ([`TalkTables::set_gender`]) as a game loads, as the party's
//! leader changes and as a creature's appearance is set to a gender.
//!
//! # Where DAOLib differs
//!
//! DAOLib's `Load` looks for a name's female table in the game's language and then in en-us whether or not the plain
//! table was found; the exe (`CTlkTable::LoadTables` 0x004E5A80) takes the female table only in the language the
//! plain one was found in, and none where no plain table was loaded. This follows the exe.

use std::sync::Arc;

use crate::tlk;

/// The language a name's table falls back on where the game's language has no file of it.
pub const FALLBACK_LANGUAGE: &str = "en-us";
/// What a female table's name adds before its extension.
const FEMALE_SUFFIX: &str = "_f";
const EXTENSION: &str = ".tlk";

/// One loaded table (`CTlkTable::TlkEntry`).
#[derive(Clone, Debug)]
pub struct Entry {
    /// The name it was loaded by, as given (`Core`, an add-in's uid): what [`TalkTables::unload`] compares.
    pub name: String,
    /// The file name that was opened (`core_en-us.tlk`, `core_en-us_f.tlk`).
    pub file: String,
    /// A `_f` table: the text a female hero is shown in a plain table's place.
    pub female: bool,
    pub table: Arc<tlk::Table>,
}

/// The game's one list of talk tables (`CTlkTable`, the global at 0x00C1D08C).
#[derive(Clone, Debug, Default)]
pub struct TalkTables {
    entries: Vec<Entry>,
}

impl TalkTables {
    pub fn new() -> Self {
        Self::default()
    }

    /// The tables in the order a lookup asks them.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Adds a table at the end.
    pub fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    /// Loads a name's tables (`CTlkTable::LoadTables` 0x004E5A80): `<name>_<language>.tlk`, or `<name>_en-us.tlk`
    /// where `has` says the manager has no file of the language (`ResMan::HasResource` 0x004C5E40), opened and added
    /// at the end; then, only where that table was added, the same name's `_f` table of the same language where `has`
    /// says there is one. False where the plain table was not added. `open` is the copy the game takes of a name in
    /// any case, read as a table; one that is there but fails to read counts as not added (the exe adds whatever bytes
    /// it finds).
    pub fn load_tables(
        &mut self,
        name: &str,
        language: &str,
        has: impl Fn(&str) -> bool,
        mut open: impl FnMut(&str) -> Option<Arc<tlk::Table>>,
    ) -> bool {
        let mut suffix = format!("_{language}");
        if !has(&format!("{name}{suffix}{EXTENSION}")) {
            suffix = format!("_{FALLBACK_LANGUAGE}");
        }
        if !self.load_file(name, &suffix, false, &mut open) {
            return false;
        }
        if has(&format!("{name}{suffix}{FEMALE_SUFFIX}{EXTENSION}")) {
            self.load_file(name, &suffix, true, &mut open);
        }
        true
    }

    /// `CTlkTable::LoadFile` (0x004E5810): `<name><suffix>[_f].tlk` opened and added at the end, kept under `name`.
    fn load_file(
        &mut self,
        name: &str,
        suffix: &str,
        female: bool,
        open: &mut dyn FnMut(&str) -> Option<Arc<tlk::Table>>,
    ) -> bool {
        let gender = if female { FEMALE_SUFFIX } else { "" };
        let file = format!("{name}{suffix}{gender}{EXTENSION}");
        let Some(table) = open(&file) else {
            return false;
        };
        self.entries.push(Entry {
            name: name.to_owned(),
            file,
            female,
            table,
        });
        true
    }

    /// Removes every table loaded under a name, compared with case (`CTlkTable::UnloadFile` 0x004E4BD0).
    pub fn unload(&mut self, name: &str) {
        self.entries.retain(|entry| entry.name != name);
    }

    /// Sets the hero's gender (`CTlkTable::SetGender` 0x004E5CF0): walking the list by place, each table of that
    /// gender (female or plain) is moved to the front, the place going on, so those tables come out ahead in reverse
    /// of their order. It is done on every call, a repeat of the same gender with them, which reverses them again.
    pub fn set_gender(&mut self, female: bool) {
        for index in 0..self.entries.len() {
            if self.entries.get(index).is_some_and(|entry| entry.female == female) {
                let entry = self.entries.remove(index);
                self.entries.insert(0, entry);
            }
        }
    }

    /// An id's text from the first table, in order, that finds it (`CTlkTable::GetString` 0x004E4990); a table that
    /// finds the id with an empty text answers it. None where no table finds it.
    pub fn get_string(&self, id: u32) -> Option<String> {
        self.entries.iter().find_map(|entry| entry.table.find_string(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tlk::tests::tlk_bytes;

    fn table(strings: &[(u32, Option<&str>)]) -> Arc<tlk::Table> {
        Arc::new(tlk::Table::parse(tlk_bytes(strings.len() + 2, strings)).unwrap())
    }

    /// Files by name, found in any case.
    fn files(names: &[&str]) -> Vec<(String, Arc<tlk::Table>)> {
        names
            .iter()
            .map(|n| ((*n).to_owned(), table(&[(1, Some(*n))])))
            .collect()
    }

    fn load(list: &mut TalkTables, files: &[(String, Arc<tlk::Table>)], name: &str, language: &str) -> bool {
        let has = |wanted: &str| files.iter().any(|(n, _)| n.eq_ignore_ascii_case(wanted));
        let open = |wanted: &str| {
            files
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(wanted))
                .map(|(_, t)| Arc::clone(t))
        };
        list.load_tables(name, language, has, open)
    }

    /// Which file each entry is: its table's text for id 1.
    fn loaded(list: &TalkTables) -> Vec<(String, bool, String)> {
        list.entries()
            .iter()
            .map(|e| (e.name.clone(), e.female, e.table.find_string(1).unwrap_or_default()))
            .collect()
    }

    fn row(name: &str, female: bool, file: &str) -> (String, bool, String) {
        (name.to_owned(), female, file.to_owned())
    }

    /// A name shall load its table of the game's language and then that language's female table, each under the
    /// name, at the end of the list.
    #[test]
    fn a_name_loads_its_languages_table_then_its_female_table() {
        let files = files(&["core_fr-fr.tlk", "core_fr-fr_f.tlk", "core_en-us.tlk"]);
        let mut list = TalkTables::new();
        assert!(load(&mut list, &files, "Core", "fr-fr"));
        assert_eq!(
            loaded(&list),
            [
                row("Core", false, "core_fr-fr.tlk"),
                row("Core", true, "core_fr-fr_f.tlk")
            ]
        );
    }

    /// Where the language has no table of the name, the en-us table shall be loaded, and the female table looked for
    /// in en-us alone.
    #[test]
    fn a_missing_language_falls_back_to_en_us_for_both_tables() {
        let files = files(&["core_en-us.tlk", "core_de-de_f.tlk"]);
        let mut list = TalkTables::new();
        assert!(load(&mut list, &files, "core", "de-de"));
        assert_eq!(loaded(&list), [row("core", false, "core_en-us.tlk")]);
    }

    /// Where the language has a plain table but no female table, en-us's female table shall not be loaded in its place.
    #[test]
    fn a_localized_plain_table_does_not_fall_back_to_en_us_female_table() {
        let files = files(&["core_fr-fr.tlk", "core_en-us.tlk", "core_en-us_f.tlk"]);
        let mut list = TalkTables::new();
        assert!(load(&mut list, &files, "core", "fr-fr"));
        assert_eq!(loaded(&list), [row("core", false, "core_fr-fr.tlk")]);
        assert_eq!(list.entries()[0].file, "core_fr-fr.tlk");
    }

    /// Where no plain table of the name is loaded, nothing shall be, its female table neither, and the load says so.
    #[test]
    fn no_plain_table_loads_no_female_table() {
        let files = files(&["mod_en-us_f.tlk"]);
        let mut list = TalkTables::new();
        assert!(!load(&mut list, &files, "mod", "en-us"));
        assert!(list.entries().is_empty());
    }

    fn gendered() -> TalkTables {
        let mut list = TalkTables::new();
        for (name, female) in [("a", false), ("b", true), ("c", false), ("d", true)] {
            list.push(Entry {
                name: name.to_owned(),
                file: name.to_owned(),
                female,
                table: table(&[]),
            });
        }
        list
    }

    fn names(list: &TalkTables) -> Vec<&str> {
        list.entries().iter().map(|e| e.name.as_str()).collect()
    }

    /// Setting a gender shall move that gender's tables ahead in reverse of their order, the rest after in theirs;
    /// and setting it again shall reverse them again.
    #[test]
    fn setting_a_gender_moves_its_tables_ahead_reversed_on_every_call() {
        let mut list = gendered();
        list.set_gender(false);
        assert_eq!(names(&list), ["c", "a", "b", "d"]);
        list.set_gender(false);
        assert_eq!(names(&list), ["a", "c", "b", "d"]);
        let mut list = gendered();
        list.set_gender(true);
        assert_eq!(names(&list), ["d", "b", "a", "c"]);
    }

    /// An id's text shall come from the first table that finds it, an empty text with them; an id no table holds
    /// shall find nothing.
    #[test]
    fn an_id_is_answered_by_the_first_table_that_finds_it_an_empty_text_too() {
        let mut list = TalkTables::new();
        for strings in [
            vec![(1, Some("first")), (3, None)],
            vec![(1, Some("second")), (2, Some("two")), (3, Some("three"))],
        ] {
            list.push(Entry {
                name: "t".to_owned(),
                file: "t".to_owned(),
                female: false,
                table: table(&strings),
            });
        }
        assert_eq!(list.get_string(1).as_deref(), Some("first"));
        assert_eq!(list.get_string(2).as_deref(), Some("two"));
        assert_eq!(list.get_string(3).as_deref(), Some(""));
        assert_eq!(list.get_string(4), None);
    }

    /// Unloading a name shall remove every table loaded under it, compared with case, and leave the others.
    #[test]
    fn unloading_a_name_removes_its_tables_compared_with_case() {
        let mut list = gendered();
        list.push(Entry {
            name: "a".to_owned(),
            file: "a_f".to_owned(),
            female: true,
            table: table(&[]),
        });
        list.unload("A");
        assert_eq!(list.entries().len(), 5);
        list.unload("a");
        assert_eq!(names(&list), ["b", "c", "d"]);
    }
}
