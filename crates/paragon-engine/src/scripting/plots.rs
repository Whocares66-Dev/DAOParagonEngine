//! The game's plots, for the running game: the install's `.plo` files read once (paragon-data's `read_plot_files`; they
//! never change while the game runs) and given to core's plot manager when a world is made; and a conversation's flag
//! read and set through core's rules with the app's scripts.

use paragon_core::world::plots::saves::load_plot_resources;
use std::sync::{Arc, OnceLock};

use super::ScriptCache;
use bevy::log::{info, warn};
use paragon_core::world::plots::plot::PlotFile;

#[derive(Default)]
struct CachedPlots(OnceLock<Arc<[PlotFile]>>);

/// The install's plot files, cached per install so runtime mod override reloads (`Index::clear_kept`) invalidate it.
fn plot_files(install: &paragon_assets::Index) -> Arc<[PlotFile]> {
    let cached = install.kept(CachedPlots::default);
    cached
        .0
        .get_or_init(|| match paragon_data::plot_files::read_plot_files(install) {
            Ok(read) => {
                for (name, error) in &read.unreadable {
                    // The enciphered add-ins' copies are listed but cannot be read; anything else is worth a warning.
                    if !error.contains("readable") {
                        warn!("{name}: {error}");
                    }
                }
                info!(
                    "plots: {} read, {} not readable",
                    read.files.len(),
                    read.unreadable.len()
                );
                read.files.into()
            }
            Err(e) => {
                warn!("plots: {e}");
                Arc::from(Vec::new())
            }
        })
        .clone()
}

/// A new world's journal and plots (`load_plot_resources`): the codex's sections, every plot entered with
/// its file's flags, the codex articles and the quest headings.
pub(crate) fn enter_plots(world: &mut paragon_core::world::World, install: &paragon_assets::Index) {
    let files = plot_files(install);
    super::install_data::with_install_data(world, install, |f| {
        load_plot_resources(&mut f.game, files.iter().cloned());
    });
}

/// A plot's flag as the engine reads it for a conversation's condition (0x007F0D30, the plot's script always called).
pub fn plot_flag(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    plot: &str,
    flag: i32,
    owner: u32,
) -> bool {
    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        paragon_core::world::plots::flags::plot_flag(&mut f.game, plot, flag, owner, true)
    })
}

/// A plot's flag set as the engine sets it for a conversation's action (0x007F0560, the plot's script always called).
pub fn set_plot_flag(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    plot: &str,
    flag: i32,
    value: bool,
    owner: u32,
) {
    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        paragon_core::world::plots::flags::set_plot_flag(&mut f.game, plot, flag, value, owner, true);
    });
}
