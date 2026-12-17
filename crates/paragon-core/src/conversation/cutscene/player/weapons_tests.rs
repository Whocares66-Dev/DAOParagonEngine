use super::weapons::*;

/// The teardown's `Actor::Reset` (0x007D8920, slot +0x8 at 0x007D8A91) runs `ActionDrawWeapon::Reset` (0x007D1260):
/// a creature the conversation keeps bound between two line cuts holds its weapons sheathed, whatever the last cut
/// drew, while the cut playing keeps its own asks.
#[test]
fn action_draw_weapon_reset_0x007d1260_leaves_a_bound_creature_sheathed_between_cuts() {
    // No cut playing (the last torn down): the bound creature sheathed.
    assert_eq!(wanted_weapons(&[], &[7]), [(7, (false, false))]);
    // A cut playing: its own asks stand; a bound creature not in it is sheathed.
    let playing = [(5, (true, true))];
    assert_eq!(
        wanted_weapons(&playing, &[5, 7]),
        [(5, (true, true)), (7, (false, false))]
    );
    // Nothing bound, nothing playing: nothing held, so the creatures are let go.
    assert!(wanted_weapons(&[], &[]).is_empty());
}

#[test]
fn weapon_requests_keep_playing_order_and_append_each_new_bound_object_once() {
    let playing = [(5, (true, false)), (5, (false, true)), (3, (true, true))];
    assert_eq!(wanted_weapons(&playing, &[3, 5]), playing);
    assert_eq!(
        wanted_weapons(&playing, &[3, 5, 7, 5, 2, 7, 2]),
        [
            (5, (true, false)),
            (5, (false, true)),
            (3, (true, true)),
            (7, (false, false)),
            (2, (false, false)),
        ]
    );
}
