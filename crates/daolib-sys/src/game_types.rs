//! The game's file types read in pure Rust over `paragon_formats`, in place of DAOLib's core through the shim (issue
//! #565): the GFF4 walker and editor, the walk grid, the clips, the wind, the talk tables, the campaign, the compiled
//! scripts, the characters' looks, the areas, the head morphs and presets, and character creation's morph config. Each
//! keeps the public names, fields and signatures the shim's wrappers had, and DAOLib's semantics.

use crate::{Error, Index};
use paragon_formats::{gda, m2da};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

mod area;
mod assets;
mod character;
mod gff4_file;
mod morph;
mod scripts;

pub use self::area::*;
pub use self::assets::*;
pub use self::character::*;
pub use self::gff4_file::*;
pub use self::morph::*;
pub use self::scripts::*;

/// A reader's error as the crate's.
fn error(e: impl std::fmt::Display) -> Error {
    Error(e.to_string())
}

/// The data tables read of one install, kept on it ([`Index::kept`]): each table file asked for, and the game's table
/// store (m2da_base and every worksheet it names, merged as `GdaStore::Load` 0x004E0BF0 merges them) built the first
/// time a merged table is asked for.
#[derive(Default)]
pub(crate) struct Tables {
    /// Each table file by its name in lower case: the copy the game takes; none where there is none or it is no table.
    files: Mutex<HashMap<String, Option<Arc<gda::Table>>>>,
    store: OnceLock<m2da::Store>,
}

impl Tables {
    /// The tables kept on an install.
    pub(crate) fn of(index: &Index) -> Arc<Self> {
        index.kept(Self::default)
    }

    /// A table file by its name ("apr_base.gda", any case), read the first time it is asked for.
    pub(crate) fn file(&self, index: &Index, name: &str) -> Option<Arc<gda::Table>> {
        let mut files = self.files.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        files
            .entry(name.to_ascii_lowercase())
            .or_insert_with_key(|name| Some(Arc::new(gda::Table::parse(index.read(name).ok()?).ok()?)))
            .clone()
    }

    /// The table store, built the first time it is asked for from every `.gda` the install lists, in the game's order
    /// (`ResMan::ListNames`, [`Index::listed_files`]).
    pub(crate) fn store(&self, index: &Index) -> &m2da::Store {
        self.store.get_or_init(|| {
            let listing = index.listed_files(".gda").unwrap_or_default();
            m2da::Store::load(&listing, |name: &str| self.file(index, name))
        })
    }

    /// A merged table by its m2da_base number.
    pub(crate) fn worksheet(&self, index: &Index, worksheet: i32) -> Option<&m2da::Merged> {
        self.store(index).find_table(worksheet)
    }
}
