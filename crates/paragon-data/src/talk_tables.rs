//! The game's talk tables: the text of every string id the game shows (a line of dialogue, an item's name, a table's
//! StrRef). [`Talks`] reads them through [`Strings`] for a male hero, rebuilds them when the hero's gender changes,
//! and answers a string by its id from the first table that holds it. The tables are read and searched by
//! paragon-formats through [`Strings`].
//!
//! Nothing is logged here: where the tables cannot be read, [`Talks::new`] and [`Talks::set_female`] give the error
//! back for the caller to report.

use paragon_assets::{Index, Strings};
use paragon_formats::gff3::{LocString, NO_STRREF};
use std::sync::{Arc, Mutex};

/// The game's talk tables (`CTlkTable`, DAOLib #106, `dev/FILES.md` "Talk tables"), read through the install: the
/// core's, the add-ins' and offers' (when the index has them) and the campaign's, searched in the game's order, the
/// first table that holds an id answering. No lookup reads a gender: the hero's being female puts the `_f` tables ahead
/// (`set_female`). Shared with the scripts' host (`GetStringByStringId`, `GetTlkTableString`), so cheap to clone.
#[derive(Clone, Default)]
pub struct Talks(Arc<Mutex<TalkState>>);

#[derive(Default)]
struct TalkState {
    index: Option<Arc<Index>>,
    female: bool,
    /// The parsed tables in the hero's search order, shared by string and template lookups.
    strings: Option<Arc<Strings>>,
}

impl Talks {
    /// The game's tables for the install the index reads, in the order for a male hero until `set_female` says
    /// otherwise. Where they cannot be read there are none, and the error comes back with them.
    pub fn new(index: Arc<Index>) -> (Self, Option<paragon_assets::Error>) {
        let (strings, unread) = match Strings::build(&index, false) {
            Ok(strings) => (Some(Arc::new(strings)), None),
            Err(e) => (None, Some(e)),
        };
        let talks = Self(Arc::new(Mutex::new(TalkState {
            index: Some(index),
            female: false,
            strings,
        })));
        (talks, unread)
    }

    /// The hero's gender as the tables' order follows it: when it changes the tables are put in the order one setting
    /// of the new gender gives from the load order (`CTlkTable::SetGender` 0x004E5CF0).
    ///
    /// `SetGender` walks its list once and moves each table of the gender set to the front (`RemoveAt(index)`,
    /// `InsertAt(entry, 0)`), on every call: as a campaign loads (0x006C7B7C), by SetPartyLeader (0x006361D5) and by
    /// the hero's appearance taking a gender (0x006A6915, 0x006A692B). The tables of that gender so end up ahead of the
    /// others in the reverse of the order they had, and a second setting of the same gender reverses them again; the
    /// other gender's tables keep the order the settings before left them.
    ///
    /// Left: the order after more than one setting. Here a setting of the gender already held changes nothing, and a
    /// change orders the tables as one setting does from the load order. The two differ only where two tables of one
    /// gender hold the same id with different text. paragon-formats' list keeps the engine's order setting by setting;
    /// [`Strings`] builds its tables whole for a gender and both lookup paths share them. The error of a reading
    /// that failed comes back.
    pub fn set_female(&self, female: bool) -> Option<paragon_assets::Error> {
        let mut state = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.female == female {
            return None;
        }
        state.female = female;
        let index = state.index.clone()?;
        match Strings::build(&index, female) {
            Ok(strings) => {
                state.strings = Some(Arc::new(strings));
                None
            }
            Err(e) => {
                state.strings = None;
                Some(e)
            }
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

    /// DAOLib's tables in the order for the hero's gender, which a template's localised text is read through.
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

    #[test]
    fn string_and_template_lookups_share_the_gendered_tables() {
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let (talks, error) = Talks::new(index);
        assert!(error.is_none(), "{error:?}");
        for female in [false, true, false] {
            assert!(talks.set_female(female).is_none());
            let strings = talks.strings().unwrap();
            assert!(!strings.tables().is_empty());
            for id in [1, 100, 1000, u32::MAX] {
                assert_eq!(talks.string(id), strings.lookup(id));
            }
            assert!(talks.set_female(female).is_none());
            assert!(Arc::ptr_eq(&strings, &talks.strings().unwrap()));
        }
    }
}
