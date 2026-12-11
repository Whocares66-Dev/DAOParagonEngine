use crate::conversation::dialogue::talks::Talks;
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(super) struct TalkStrings {
    tables: Option<Arc<paragon_assets::Strings>>,
    strings: HashMap<u32, String>,
}

impl TalkStrings {
    /// Updates the cached talk-table snapshot and returns `true` when the active `Strings` table changed.
    pub(super) fn update_tables(&mut self, talks: &Talks) -> bool {
        let current = talks.strings();
        let same = match (&self.tables, &current) {
            (Some(before), Some(after)) => Arc::ptr_eq(before, after),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.strings.clear();
            self.tables = current;
        }
        !same
    }

    pub(super) fn resolve<'a>(&'a mut self, name: &'a paragon_core::world::state::object::TlkString) -> &'a str {
        if let Some(text) = &name.text {
            return text;
        }
        let Some(id) = name.strref.and_then(|id| u32::try_from(id).ok()) else {
            return "";
        };
        self.get(id)
    }

    pub(super) fn get(&mut self, id: u32) -> &str {
        self.strings.entry(id).or_insert_with(|| {
            self.tables
                .as_ref()
                .and_then(|tables| tables.lookup(id))
                .unwrap_or_default()
        })
    }
}

pub(super) fn replace_text(target: &mut String, text: &str) {
    if target != text {
        target.clear();
        target.push_str(text);
    }
}
