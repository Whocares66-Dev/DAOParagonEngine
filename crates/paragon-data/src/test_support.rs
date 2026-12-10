//! What this crate's tests over the player's install share: the install's index, built once per process.

use paragon_assets::Index;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// The install's index, built once per process; none where the game is not installed (the test then has nothing to read
/// and returns). `PARAGON_GAME` names the install, GOG's otherwise.
pub(crate) fn install() -> Option<Arc<Index>> {
    static INSTALL: OnceLock<Option<Arc<Index>>> = OnceLock::new();
    INSTALL
        .get_or_init(|| {
            let game = game()?;
            let cache = std::env::temp_dir().join("paragon-index");
            Some(Arc::new(Index::build(&game, None, Some(&cache)).expect("index")))
        })
        .clone()
}

pub(crate) fn game() -> Option<PathBuf> {
    let path = std::env::var_os("PARAGON_GAME").map_or_else(|| PathBuf::from(GOG_INSTALL), PathBuf::from);
    path.join("bin_ship").exists().then_some(path)
}

pub(crate) const GOG_INSTALL: &str = r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins";
