//! The player's profile (`Settings\Profile.dap`) read through `paragon_formats::profile` (DAOLib #310); skipped where
//! this machine has none.

use paragon_assets::player_profile;

#[test]
fn the_players_profile_reads() {
    let Some(account) = player_profile::read_player() else {
        return;
    };
    // An unlocked name has a record of the account's with a count over 0 or a blob entry; none is empty.
    assert!(account.unlocked.iter().all(|n| !n.is_empty()));
    assert!(account.achievements.iter().all(|a| a.index >= 0 && a.count >= 0));
}

#[test]
fn bytes_that_are_not_a_profile_are_refused() {
    assert!(paragon_formats::profile::read(b"not a profile at all").is_err());
}
