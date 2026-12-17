//! The review screen asks for this path in the host's save_info_steps, even without a GFF4 writer.

use crate::game_modes::chargen::gui_char_gen::chr_path;
use std::path::Path;

/// CharGenSaveInfo (0x007371C0, 0x0073726C..0x0073738B) uses the creature's name in the player's folder.
/// Without a hero it uses Hero. The host must also reject names that could escape the folder.
#[test]
fn the_character_file_is_named_for_the_hero_in_the_players_folder() {
    let players = Path::new("players");
    for (folder, name, file) in [
        ("AnaMaria1", Some("Ana Maria"), Some("AnaMaria1/Ana Maria.chr")),
        ("Fresh", Some("Ana Maria"), Some("Fresh/Ana Maria.chr")),
        ("Kept", None, Some("Kept/Hero.chr")),
        ("Kept", Some(""), Some("Kept/.chr")),
        ("Kept", Some("../x"), None),
    ] {
        assert_eq!(
            chr_path(players, folder, name),
            file.map(|p| players.join(p)),
            "{name:?}"
        );
    }
}
