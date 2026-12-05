//! The game's talk tables: the text of every string id the game shows (a line of dialogue, an item's name, a table's
//! StrRef). [`Talks`] reads them through the install once, in the order for a male hero; reads them again in the other
//! order when the hero's gender changes; and answers a string by its id from the first table that holds it.
//!
//! Nothing is logged here: where the tables cannot be read, [`Talks::new`] and [`Talks::set_female`] give the error back
//! for the caller to report.

use daolib_sys::{Index, Strings};
use std::sync::{Arc, Mutex};

/// The game's talk tables (core's `install::Strings`, DAOLib #106, `dev/FILES.md` "Talk tables"), read through the
/// install: the core's, the add-ins' and offers' (when the index has them) and the campaign's, searched in the
/// game's order, the first table that holds an id answering. No lookup reads a gender: the hero's being female puts
/// the `_f` tables ahead (`set_female`). Shared with the scripts' host (`GetStringByStringId`, `GetTlkTableString`),
/// so cheap to clone.
#[derive(Clone, Default)]
pub struct Talks(Arc<Mutex<TalkState>>);

#[derive(Default)]
struct TalkState {
    index: Option<Arc<Index>>,
    female: bool,
    strings: Option<Arc<Strings>>,
}

impl Talks {
    /// The game's tables for the install the index reads, in the order for a male hero until `set_female` says
    /// otherwise. Where they cannot be read there are none, and the error comes back with them.
    pub fn new(index: Arc<Index>) -> (Self, Option<daolib_sys::Error>) {
        let (strings, unread) = Self::build(&index, false);
        let talks = Self(Arc::new(Mutex::new(TalkState {
            index: Some(index),
            female: false,
            strings,
        })));
        (talks, unread)
    }

    fn build(index: &Index, female: bool) -> (Option<Arc<Strings>>, Option<daolib_sys::Error>) {
        match Strings::build(index, female) {
            Ok(s) => (Some(Arc::new(s)), None),
            Err(e) => (None, Some(e)),
        }
    }

    /// The hero's gender as the tables' order follows it: when it changes the tables are read again in the other
    /// order (core's `TalkTables(index, female)`, the load order with one setting applied).
    ///
    /// `CTlkTable::SetGender` (0x004E5CF0) walks its list once and moves each table of the gender set to the front
    /// (`RemoveAt(index)`, `InsertAt(entry, 0)`), on every call: as a campaign loads (0x006C7B7C), by SetPartyLeader
    /// (0x006361D5) and by the hero's appearance taking a gender (0x006A6915, 0x006A692B). The tables of that gender
    /// so end up ahead of the others in the reverse of the order they had, and a second setting of the same gender
    /// reverses them again; the other gender's tables keep the order the settings before left them.
    ///
    /// Left: the order after more than one setting. Here a setting of the gender already held changes nothing, and a
    /// change reads the tables in the order one setting gives from the load order. The two differ only where two
    /// tables of one gender hold the same id with different text. Keeping the engine's order needs the tables built
    /// reordered in place, which core's `Strings` (built whole for a gender) does not offer: a need of DAOLib's.
    /// The error of a reading that failed comes back; there are then no tables.
    pub fn set_female(&self, female: bool) -> Option<daolib_sys::Error> {
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.female == female {
            return None;
        }
        state.female = female;
        let index = state.index.clone()?;
        let (strings, unread) = Self::build(&index, female);
        state.strings = strings;
        unread
    }

    /// The install the tables were read through; none for tables made empty.
    pub fn index(&self) -> Option<Arc<Index>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .index
            .clone()
    }

    /// The tables in the order for the hero's gender.
    pub fn strings(&self) -> Option<Arc<Strings>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .strings
            .clone()
    }

    /// A string by its id, from the first table that has it, in the order of the hero's gender.
    pub fn string(&self, id: u32) -> Option<String> {
        self.strings()?.lookup(id)
    }

    /// A template's localised text as the game shows it (core's `install::TextOf`, which `read` asks of the tables
    /// given): none where the template has no such field or the text is empty.
    pub fn text_of(&self, read: impl FnOnce(&Strings) -> Option<String>) -> Option<String> {
        let strings = self.strings()?;
        read(&strings).filter(|t| !t.is_empty())
    }
}
