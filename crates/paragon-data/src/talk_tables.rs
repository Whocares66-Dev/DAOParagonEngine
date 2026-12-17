//! The game's talk tables: the text of every string id the game shows (a line of dialogue, an item's name, a table's
//! StrRef). [`Talks`] loads them once through [`Strings`] (`CTlkTable::LoadTables` 0x004E5A80), reorders them in
//! memory on every [`Talks::set_gender`] call (`CTlkTable::SetGender` 0x004E5CF0), and answers a string by its id from
//! the first table that holds it.
//!
//! Nothing is logged here: where the tables cannot be read, [`Talks::new`] gives the error back for the caller to
//! report.

use paragon_assets::{Index, Strings};
use paragon_formats::gff3::{LocString, NO_STRREF};
use paragon_formats::talk_tables::TalkTables;
use std::sync::{Arc, Mutex};

/// The game's talk tables (`CTlkTable`, 0x00C1D08C), loaded once through the install: core, add-ins, offers, packages,
/// and campaign tables searched in order, the first table that holds an id answering. No lookup reads a gender: each
/// [`Talks::set_gender`] call reorders that gender's tables to the front (`CTlkTable::SetGender` 0x004E5CF0). Shared
/// with the scripts' host (`GetStringByStringId`, `GetTlkTableString`), so cheap to clone.
#[derive(Clone, Default)]
pub struct Talks(Arc<Mutex<TalkState>>);

#[derive(Default)]
struct TalkState {
    index: Option<Arc<Index>>,
    /// The parsed tables in their current search order, shared by string and template lookups.
    strings: Option<Arc<Strings>>,
}

impl Talks {
    /// The game's tables for the install the index reads, in raw load order (`CTlkTable::LoadTables` 0x004E5A80) until
    /// [`Self::set_gender`] reorders them. If an individual table fails to read, every other readable table is still
    /// kept and the failed path(s) and error(s) are returned alongside the loaded tables.
    pub fn new(index: Arc<Index>) -> (Self, Option<paragon_assets::Error>) {
        let talks = Self::default();
        let unread = talks.reload(index);
        (talks, unread)
    }

    /// Reloads all talk tables from `index` in place so every clone of this [`Talks`] handle
    /// (including active movie hooks) immediately sees the new campaign's `.tlk` tables and `Index`.
    pub fn reload(&self, index: Arc<Index>) -> Option<paragon_assets::Error> {
        let (strings, errors) = Strings::load_with_errors(&index);
        let unread = if errors.is_empty() {
            None
        } else {
            let combined = errors.into_iter().map(|e| e.0).collect::<Vec<_>>().join("; ");
            Some(paragon_assets::Error(combined))
        };
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.index = Some(index);
        state.strings = Some(Arc::new(strings));
        unread
    }

    /// Wraps an already-loaded [`TalkTables`] with no backing [`Index`].
    pub fn from_tables(tables: TalkTables) -> Self {
        Self(Arc::new(Mutex::new(TalkState {
            index: None,
            strings: Some(Arc::new(Strings::from_tables(tables))),
        })))
    }

    /// Publish the leader's search order through [Strings::set_gender]. Snapshot readers and
    /// weak-pointer caches retain their previous identity, even on repeated calls for the same gender.
    pub fn set_gender(&self, female: bool) {
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(strings) = &mut state.strings {
            Arc::make_mut(strings).set_gender(female);
        }
    }

    /// The install the tables were read through; none for tables made empty.
    pub fn index(&self) -> Option<Arc<Index>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .index
            .clone()
    }

    /// The loaded tables in their current search order, which a template's localised text is read through.
    pub fn strings(&self) -> Option<Arc<Strings>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .strings
            .clone()
    }

    /// A string by its id, from the first table that has it, in the order of the hero's gender
    /// (`CTlkTable::GetString` 0x004E4990).
    pub fn string(&self, id: u32) -> Option<String> {
        self.strings()?.lookup(id)
    }

    /// A template's localised string as the game shows it: the LocString field's reader (`ReadFieldCExoLocString`
    /// 0x00A37300) keeps its string id and its first own string alone, and the text's getter (`LocString::GetText`
    /// 0x004D1EB0) looks the id up in the tables (0x004E4990) only where the field has no string of its own. The own
    /// string's bytes are each the character of its value, as the C runtime widens them in its default locale
    /// (0x004C42B0; inferred, as DAOLib's `install::TextOf` reads it); an id of none with no string of its own is "".
    pub fn loc_text(&self, loc: &LocString<'_>) -> String {
        match loc.strings.first() {
            Some((_, own)) => own.iter().copied().map(char::from).collect(),
            None if loc.strref != NO_STRREF => self.string(loc.strref).unwrap_or_default(),
            None => String::new(),
        }
    }

    /// [`Self::loc_text`] of a template's field, none where the template has no such field or the text is empty.
    pub fn text_of(&self, loc: Option<LocString<'_>>) -> Option<String> {
        loc.map(|l| self.loc_text(&l)).filter(|t| !t.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::{talk_tables::Entry, tlk};

    fn entry(name: &str, female: bool, strings: &[(u32, Option<&str>)]) -> Entry {
        Entry {
            name: name.to_owned(),
            file: name.to_owned(),
            female,
            table: Arc::new(tlk::Table::parse(tlk::encode(strings)).unwrap()),
        }
    }

    /// CTlkTable::SetGender (0x004E5CF0) reverses the matching tables on
    /// every call. The HUD and GUI text caches use Arc identity for invalidation.
    #[test]
    fn repeated_same_gender_and_switches_reorder_duplicate_ids_and_invalidate_arc() {
        let mut tables = TalkTables::new();
        tables.push(entry("core", false, &[(1, Some("core_m")), (2, Some("core_only"))]));
        tables.push(entry("core_f", true, &[(1, Some("core_f"))]));
        tables.push(entry("sp", false, &[(1, Some("sp_m"))]));
        tables.push(entry("sp_f", true, &[(1, Some("sp_f"))]));

        let talks = Talks::from_tables(tables);
        assert_eq!(talks.string(1).as_deref(), Some("core_m"));

        for (female, expected) in [
            (false, "sp_m"),
            (false, "core_m"),
            (true, "sp_f"),
            (true, "core_f"),
            (false, "sp_m"),
        ] {
            let previous = talks.strings().unwrap();
            talks.set_gender(female);
            let current = talks.strings().unwrap();
            assert!(!Arc::ptr_eq(&previous, &current));
            assert_eq!(talks.string(1).as_deref(), Some(expected));
            assert_eq!(current.lookup(1).as_deref(), Some(expected));
            assert_eq!(talks.string(2).as_deref(), Some("core_only"));
            assert_eq!(talks.string(3), None);
            // FindString (0x004E47F0) compares the key before testing for a free slot.
            assert_eq!(talks.string(u32::MAX).as_deref(), Some(""));
        }
    }

    #[test]
    fn later_talk_table_read_error_preserves_loaded_core_strings_and_reports_path() {
        let root = std::env::temp_dir().join(format!("paragon_talk_table_partial_err_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let core_tlk = root.join("packages/core/data/talktables");
        let sp_tlk = root.join("modules/single player/data/talktables");
        std::fs::create_dir_all(&core_tlk).unwrap();
        std::fs::create_dir_all(&sp_tlk).unwrap();

        let core_path = core_tlk.join("core_en-us.tlk");
        let sp_path = sp_tlk.join("singleplayer_en-us.tlk");
        std::fs::write(&core_path, tlk::encode(&[(42, Some("Core Dialogue Line"))])).unwrap();
        std::fs::write(&sp_path, tlk::encode(&[(99, Some("Campaign Line"))])).unwrap();

        // Index both tables while healthy, then replace the later table with a directory so reading it triggers an I/O read error.
        let index = Arc::new(Index::build(&root, None, None).expect("index temp install"));
        std::fs::remove_file(&sp_path).unwrap();
        std::fs::create_dir(&sp_path).unwrap();

        let (talks, error) = Talks::new(index);
        let err = error.expect("read error on later table must be surfaced");
        assert!(
            err.0.contains("singleplayer_en-us.tlk"),
            "error should name failed table path: {}",
            err.0
        );
        assert_eq!(
            talks.string(42).as_deref(),
            Some("Core Dialogue Line"),
            "core talk table strings must survive a later table read error"
        );
        assert_eq!(talks.string(99), None);

        let _ = std::fs::remove_dir_all(&root);
    }
}
