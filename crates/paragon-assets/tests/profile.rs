//! The player's profile (Settings\Profile.dap) read through core (DAOLib #310); skipped where this machine has none.

use paragon_assets::Profile;

#[test]
fn the_players_profile_reads() {
    let Some(profile) = Profile::read_player() else {
        return;
    };
    assert!(profile.has_account);
    // An unlocked name has a record of the account's with a count over 0 or a blob entry; none is empty.
    assert!(profile.unlocked.iter().all(|n| !n.is_empty()));
    assert!(profile.achievements.iter().all(|a| a.id >= 0 && a.count >= 0));
}

#[test]
fn bytes_that_are_not_a_profile_are_refused() {
    assert!(Profile::parse(b"not a profile at all").is_err());
}
