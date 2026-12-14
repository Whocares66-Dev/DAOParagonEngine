//! App profile path and lifecycle hooks.
use bevy::prelude::*;
pub use paragon_data::save::profile::{OwnProfile, profile_file, profile_file_from};
use std::path::{Path, PathBuf};

pub(crate) fn profile_file_in(world: &World) -> PathBuf {
    profile_file_from(crate::settings::Settings::in_world(world).saves_dir.as_deref())
}

/// The profile written from the rules' interface: a save's last step and the end, as the engine's.
pub fn write(interface: &paragon_core::gui::Interface) {
    write_to(interface, &profile_file());
}

/// Successful direct saves and the save worker both publish profile progress
/// to Paragon's own settings, regardless of where the .das was written.
pub(crate) fn write_current(world: &World) {
    write_to(
        world.resource::<paragon_core::gui::Interface>(),
        &profile_file_in(world),
    );
}

pub(super) fn write_to(interface: &paragon_core::gui::Interface, path: &Path) {
    if let Err(e) = OwnProfile::of(interface).write(path) {
        warn!("profile: {e}");
    }
}

/// The end of the game: the profile is written (`OnlineFeatures::Shutdown` 0x004031F0 → 0x0048A030).
pub(super) fn write_at_exit(
    mut exits: MessageReader<AppExit>,
    interface: Option<Res<paragon_core::gui::Interface>>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    if exits.read().next().is_some()
        && let Some(interface) = interface
    {
        let path = profile_file_from(settings.as_ref().and_then(|s| s.saves_dir.as_deref()));
        write_to(&interface, &path);
    }
}
