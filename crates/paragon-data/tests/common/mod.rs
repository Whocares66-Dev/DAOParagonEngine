//! Shared live-install helpers for `paragon-data` integration tests: locates the Dragon Age: Origins install
//! (`PARAGON_GAME` or the detected default), panics when `PARAGON_GAME` is set to a path lacking `bin_ship`, and
//! caches the built [`Index`] once per test process.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use paragon_assets::Index;

/// Either a game install directory ([`PathBuf`]) or its process-cached [`Arc<Index>`].
pub trait InstallTarget: Sized {
    fn open() -> Option<Self>;
}

impl InstallTarget for PathBuf {
    fn open() -> Option<Self> {
        let game = paragon_assets::game_install();
        if game.join("bin_ship").exists() {
            return Some(game);
        }
        if std::env::var_os("PARAGON_GAME").is_some_and(|v| !v.is_empty()) {
            panic!(
                "PARAGON_GAME is set to {}, but {} does not exist",
                game.display(),
                game.join("bin_ship").display()
            );
        }
        None
    }
}

impl InstallTarget for Arc<Index> {
    fn open() -> Option<Self> {
        static INSTALL: OnceLock<Option<Arc<Index>>> = OnceLock::new();
        INSTALL
            .get_or_init(|| {
                let game = PathBuf::open()?;
                let cache = std::env::temp_dir().join("paragon-index");
                Some(Self::new(Index::build(&game, None, Some(&cache)).expect("index")))
            })
            .clone()
    }
}

/// Opens the configured game install as `T` (`PathBuf` or process-cached `Arc<Index>`).
pub fn open<T: InstallTarget>() -> Option<T> {
    T::open()
}
