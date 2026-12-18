use super::weapons::*;

/// The teardown's `Actor::Reset` (0x007D8920, slot +0x8 at 0x007D8A91) runs `ActionDrawWeapon::Reset` (0x007D1260):
/// a creature the conversation keeps bound between two line cuts holds its weapons sheathed, whatever the last cut
/// drew, while the cut playing keeps its own asks.
#[test]
fn action_draw_weapon_reset_0x007d1260_leaves_a_bound_creature_sheathed_between_cuts() {
    let mut wants = Vec::new();
    include_bound_weapons(&mut wants, &[7]);
    assert_eq!(wants, [(7, (false, false))]);

    wants.clear();
    wants.push((5, (true, true)));
    include_bound_weapons(&mut wants, &[5, 7]);
    assert_eq!(wants, [(5, (true, true)), (7, (false, false))]);

    wants.clear();
    include_bound_weapons(&mut wants, &[]);
    assert!(wants.is_empty());
}

#[test]
fn weapon_requests_keep_playing_order_and_append_each_new_bound_object_once() {
    let playing = [(5, (true, false)), (5, (false, true)), (3, (true, true))];
    let mut wants = playing.to_vec();
    include_bound_weapons(&mut wants, &[3, 5]);
    assert_eq!(wants, playing);
    include_bound_weapons(&mut wants, &[3, 5, 7, 5, 2, 7, 2]);
    assert_eq!(&wants[..3], &playing);
    assert_eq!(wants[3..], [(7, (false, false)), (2, (false, false))]);
}
