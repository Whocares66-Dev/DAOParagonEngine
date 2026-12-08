use std::path::Path;

use crate::{Error, Result, campaign, install, language, profile, texture_folder, voice};

/// An install's index, and what Paragon's own readers keep of it ([`Index::kept`]).
pub struct Index(install::InstallIndex, Kept);

/// Values made of an install by Paragon's own readers (paragon-data's tables), one of a type, dropped with the index.
#[derive(Default)]
struct Kept(std::sync::Mutex<Vec<std::sync::Arc<dyn std::any::Any + Send + Sync>>>);

impl Index {
    /// The value of type `T` kept on this install, made by `make` the first time it is asked for, the same one
    /// after. `make` runs under the lock that guards the kept values, so it asks for no other kept value.
    pub fn kept<T: std::any::Any + Send + Sync>(&self, make: impl FnOnce() -> T) -> std::sync::Arc<T> {
        let mut kept = self.1.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(found) = kept.iter().find(|value| value.as_ref().is::<T>()) {
            return std::sync::Arc::clone(found).downcast::<T>().expect("matched kept type");
        }
        let made = std::sync::Arc::new(make());
        kept.push(made.clone());
        made
    }
}

/// An add-in AddIns.xml lists (what the add-in manager's `AddInRecord` holds): its name and its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddInRecord {
    /// The record's name (+0x1C): "PRC_CP1_Cailan".
    pub name: String,
    /// Its title in the game's language (`AddInRecord::GetLocalizedText` 0x005EDEE0): the Title's
    /// text in the Locale, en-us's for a Locale it has no slot for, never the DefaultText; empty where it has none.
    pub title: String,
}

impl Index {
    /// Reads an install: every source, every archive's directory, in the game's order.
    /// `cache` keeps the directories between runs (seconds saved each start).
    pub fn build(game: &Path, documents: Option<&Path>, cache: Option<&Path>) -> Result<Self> {
        Self::build_with_copies(game, documents, cache, None)
    }

    /// [`Index::build`] with a local folder of plain copies of encrypted/compressed archives.
    pub fn build_with_copies(
        game: &Path,
        documents: Option<&Path>,
        cache: Option<&Path>,
        copies: Option<&Path>,
    ) -> Result<Self> {
        let _phase = profile::phase("core Index::build");
        let options = install::Options {
            campaign: campaign(),
            language: language(),
            voice: voice(),
            textures: texture_folder().to_owned(),
            plugins: None,
            cache: cache.map(Path::to_path_buf),
            archive_copies: copies.map(Path::to_path_buf),
        };
        let inner = install::InstallIndex::build_with_options(game, documents, options).map_err(Error)?;
        Ok(Self(inner, Kept::default()))
    }

    /// Whether an add-in is installed, enabled in AddIns.xml and wholly readable:
    /// what the scripts' GetPRCEnabled and IsPackageLoaded ask. `uid` in any case ("DAO_PRC_CP_1").
    pub fn whole(&self, uid: &str) -> bool {
        self.0.whole(uid)
    }

    /// How many add-ins AddIns.xml lists (the exe's add-in manager's list, which `IsPRCAvailable` counts).
    pub fn addin_count(&self) -> u32 {
        self.0.addin_count()
    }

    /// The add-ins AddIns.xml lists, in its order (the add-in manager's records, which the credits' entries walk,
    /// 0x0064D7A0): each one's name (the record's +0x1C) and title in the game's language ([`language`]).
    pub fn addins(&self) -> Vec<AddInRecord> {
        self.addins_in(&language())
    }

    /// [`Index::addins`] with the options' Locale given.
    pub fn addins_in(&self, locale: &str) -> Vec<AddInRecord> {
        self.0
            .addins()
            .iter()
            .map(|entry| AddInRecord {
                name: entry.name.clone(),
                title: entry.title_in(locale).to_owned(),
            })
            .collect()
    }

    /// Every resource's name, lower case, sorted.
    pub fn names(&self) -> impl Iterator<Item = String> + '_ {
        self.0.names().map(str::to_owned)
    }

    /// Whether [`Index::read`] finds a copy of the resource to read (the read itself can still fail).
    pub fn has(&self, name: &str) -> bool {
        self.0.has(name)
    }

    /// The path of the first copy the game takes that is a file of its own (a Bink movie: the engine finds those among
    /// its folder sources, never in an archive).
    pub fn file(&self, name: &str) -> Option<std::path::PathBuf> {
        self.0.file(name)
    }

    /// The bytes of the copy the game takes (a level's own copies count).
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let _phase = profile::phase("core Index::read");
        self.0.read(name).map_err(|e| Error(e.to_string()))
    }

    /// The bytes of the copy the game takes with no plugin override installed.
    pub fn read_shipped(&self, name: &str) -> Result<Vec<u8>> {
        self.0.read_shipped(name).map_err(|e| Error(e.to_string()))
    }

    /// The table files whose names start with `prefix` (any case), in the order the game lists them.
    pub fn prefix_files(&self, prefix: &str) -> Result<Vec<String>> {
        Ok(self.0.prefixed(prefix))
    }

    /// The files of a type (`extension` with its dot, any case: ".map"), in the order the game lists them.
    pub fn listed_files(&self, extension: &str) -> Result<Vec<String>> {
        Ok(self.0.listed(extension))
    }

    pub(crate) fn talk_table_order(&self) -> Vec<(String, bool)> {
        self.0.talk_table_order()
    }

    pub(crate) fn read_text_copy(&self, name: &str) -> Result<Vec<u8>> {
        self.0.read_text_copy(name).map_err(|e| Error(e.to_string()))
    }
}
