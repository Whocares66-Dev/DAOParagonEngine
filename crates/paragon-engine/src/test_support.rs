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

/// A fresh empty install index for tests that register virtual files or override folders on it.
pub(crate) fn fresh_empty_install() -> Arc<Index> {
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
    Arc::new(Index::build(&empty, None, None).expect("empty install index"))
}

/// An empty install index, built once per process for read-only tests that need an [`Index`] with no game files.
pub(crate) fn empty_install() -> Arc<Index> {
    static EMPTY: OnceLock<Arc<Index>> = OnceLock::new();
    EMPTY.get_or_init(fresh_empty_install).clone()
}

/// The install's index for `campaign`, built once per `(process, campaign)` with the disk cache;
/// none where the game is not installed (the test then has nothing to read and returns).
pub fn install_for_campaign(campaign: &str) -> Option<Arc<Index>> {
    static CAMPAIGNS: OnceLock<Mutex<HashMap<String, Arc<Index>>>> = OnceLock::new();
    let game = game()?;
    let key = campaign.to_ascii_lowercase();
    let mut map = CAMPAIGNS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(index) = map.get(&key) {
        return Some(index.clone());
    }
    let cache = std::env::temp_dir().join("paragon-index");
    let index = Arc::new(Index::build_for_campaign(&game, None, Some(&cache), campaign).expect("index"));
    map.insert(key, index.clone());
    Some(index)
}

/// The install's index, built once per process; none where the game is not installed (the test then has nothing to read
/// and returns).
pub fn install() -> Option<Arc<Index>> {
    install_for_campaign("Single Player")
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
    let ground = Ground::read(&install, level);
    grounds.insert(level.to_owned(), ground.clone());
    Some(ground)
}

#[path = "../../paragon-formats/tests/support/gff3.rs"]
pub mod fixture;

/// One RGBA texel under a DDS header: its size, flags, height and width, then the pixel format.
pub(crate) fn one_texel_dds() -> Vec<u8> {
    let mut texel = b"DDS ".to_vec();
    texel.resize(128, 0);
    for (at, value) in [
        (4, 124_u32),
        (8, 0x1007),
        (12, 1),
        (16, 1),
        (76, 32),
        (80, 0x41),
        (88, 32),
        (92, 0xff),
        (96, 0xff00),
        (100, 0x00ff_0000),
        (104, 0xff00_0000),
        (108, 0x1000),
    ] {
        texel[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    texel.extend([40, 80, 120, 255]);
    texel
}
