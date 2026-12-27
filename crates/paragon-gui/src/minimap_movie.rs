//! The console's minimap, `gp_minimap.gfx`: it draws its own creatures.

use crate::as2::{self, boolean, member, path, run, set_member, this};
use crate::patch;

/// The console's engine draws the minimap's creatures into a picture of its own, `GuiMinimapIcons`, which the PC's has
/// not. The movie also has the PC's way, a `CreatureIcon` for each creature of the batch, which its `SharedMap` takes
/// with `m_bUseNativeCreatureIcons` off, as the console's own full map does: here the minimap's takes it too.
///
/// Returns `None` where it is not that movie.
pub fn draw_its_own_creatures(movie: &[u8]) -> Option<Vec<u8>> {
    if !as2::holds_name(movie, "m_bUseNativeCreatureIcons") {
        return None;
    }
    let map = || path("SharedLibrary", &["SharedMap", "prototype"]);
    let initialize = patch::function_with_params(
        &["a_mcMap"],
        &patch::join(&[
            set_member(this(), "m_bUseNativeCreatureIcons", boolean(false)),
            run(this(), "_paragonInitialize", vec![as2::param(0)]),
        ]),
    );
    patch::append_do_action(
        movie,
        &patch::join(&[
            set_member(map(), "_paragonInitialize", member(map(), "Initialize")),
            set_member(map(), "Initialize", initialize),
        ]),
    )
}
