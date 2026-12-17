//! What the tests that read the player's install share (#405). Building the install's index and reading a level's
//! collision cost seconds each, so the tests that need them take one per process, not one apiece.
//!
//! Everything here is read-only for the tests that use it: a test that adds shapes to a level, or otherwise changes
//! what it was given, reads its own level with `Ground::read`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use paragon_assets::Index;

use crate::movement::ground::Ground;

/// The install (`paragon_assets::game_install`); none where it is not there.
pub fn game() -> Option<PathBuf> {
    let game = paragon_assets::game_install();
    game.join("bin_ship").exists().then_some(game)
}

/// The install's index, built once per process; none where the game is not installed (the test then has nothing to read
/// and returns).
pub fn install() -> Option<Arc<Index>> {
    static INSTALL: OnceLock<Option<Arc<Index>>> = OnceLock::new();
    INSTALL
        .get_or_init(|| {
            let game = game()?;
            let cache = std::env::temp_dir().join("paragon-index");
            Some(Arc::new(
                Index::build_for_campaign(&game, None, Some(&cache), "Single Player").expect("index"),
            ))
        })
        .clone()
}

/// A level's collision scene, read once per process, for tests that only query it. The scene builds its controller
/// scene lazily, which is a cache: no query's answer depends on which test built it.
pub fn shared_ground(level: &str) -> Option<Ground> {
    static GROUNDS: OnceLock<Mutex<HashMap<String, Ground>>> = OnceLock::new();
    let install = install()?;
    // Held through the read: two tests wanting the same level wait for one load rather than making two.
    let mut grounds = GROUNDS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(ground) = grounds.get(level) {
        return Some(ground.clone());
    }
    let ground = Ground::read(&install, level).walk().cloned()?;
    grounds.insert(level.to_owned(), ground.clone());
    Some(ground)
}

#[path = "../../paragon-formats/tests/support/gff3.rs"]
pub mod fixture;
