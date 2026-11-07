//! The contracts of the ability chain's animation functions: `CCCreature::SetCombatTrees` (0x006A7F30), `CSSubActionHandler::SetWeaponState`
//! (0x007A4F90), through core's public API.

use paragon_core::animation::body_overlay::{COMBAT_TREES_BLEND, Slot0, slot0_weight, slot1_weight};
use paragon_core::animation::look_at::Switches;
use paragon_core::performing::{
    COMBAT_TREES_REPLAY_BLEND, TreeSlot, as_asked_trees, combat_trees_replay, overlay_path_trees, overlay_row,
    tree_order, weapon_state_wanted,
};

/// 0x006A8171 (on or off) and 0x006A8194, 0x006A81BC, 0x006A823C: the order the trees are searched in. Out of combat the
/// own tree and the entry's +0x7C come before a still-active mode's tree, so a row both have is the own's; in combat the
/// modes' trees are first, then the style's, the own, and +0x7C last.
#[test]
fn set_combat_trees_orders_the_trees_0x006a8171() {
    use TreeSlot::*;
    // 0x006A8171 taken (on), 0x006A81BC (+0x7C to the end), 0x006A823C (each mode's BlendTree to the front).
    assert_eq!(tree_order(true), [Applied, Style, Own, Extra]);
    // 0x006A8171 not taken (off), 0x006A8194 (+0x7C to 0), the own tree moved to 0.
    assert_eq!(tree_order(false), [Extra, Own, Applied, Style]);
    let own_before_applied = |on: bool| {
        let o = tree_order(on);
        o.iter().position(|s| *s == Own) < o.iter().position(|s| *s == Applied)
    };
    assert!(own_before_applied(false) && !own_before_applied(true));
}

/// 0x006A82DA: the current animation is played again where the root tree of its clip changed, compared without case; a
/// tree that did not change (or an animation with no tree before and after) is not played again, 0x006A8113 and 0x006A827F
/// reading a null name as empty. The replay's blend rate is 2.5 (0x006A8301, `Play(anim, 1.0, 2.5, 1)`).
#[test]
fn set_combat_trees_replays_where_the_root_tree_changed_0x006a82da() {
    assert!(combat_trees_replay(Some("combat_humanoid"), Some("humanoid")));
    assert!(!combat_trees_replay(Some("Humanoid"), Some("humanoid")));
    // 0x006A8113 taken (null before), 0x006A827F not taken (null after): both empty.
    assert!(!combat_trees_replay(None, None));
    assert!(combat_trees_replay(None, Some("humanoid")));
    assert_eq!(COMBAT_TREES_REPLAY_BLEND, 2.5);
}

/// 0x006A7F97: both body overlay slots are asked again at 3.0 with `CCCreature` +0xB29 (the combat flag `SetCombatSpeed`
/// 0x00A631D0 writes) set, which gives each 0: a woman in armour and a man through slot 1 lose their overlay in combat.
#[test]
fn set_combat_trees_asks_the_body_overlay_again_0x006a7f97() {
    let armour = |flag_b29: bool| Slot0 {
        human_female: true,
        flag_b29,
        chest: Some(paragon_core::animation::body_overlay::ChestItem {
            armour_class: 12,
            row_named: false,
        }),
        global_13: 0.1,
    };
    assert_eq!(slot0_weight(&armour(false)), 0.2);
    assert_eq!(slot0_weight(&armour(true)), 0.0);
    assert_eq!(slot1_weight(true, true, false, 0.2), 0.2);
    assert_eq!(slot1_weight(true, true, true, 0.2), 0.0);
    assert_eq!(COMBAT_TREES_BLEND, 3.0);
}

/// 0x007A5002 (HasAnimation false: SetCombatTrees(wanted)), 0x007A502E (in combat: return) and 0x007A5036 (sheathing:
/// return): the overlay path's last `SetCombatTrees`, and the rows it plays: 0x007A4FF1, 108 draws and 109 sheathes.
#[test]
fn set_weapon_state_overlay_path_trees_0x007a502e() {
    assert_eq!(overlay_row(true), 108);
    assert_eq!(overlay_row(false), 109);
    // A draw out of combat: SetCombatTrees(1), the clip played, declined or missing.
    assert_eq!(overlay_path_trees(true, false, true), Some(true));
    assert_eq!(overlay_path_trees(false, false, true), Some(true));
    // A draw in combat: only the clipless one (0x007A5002 taken) sets the trees.
    assert_eq!(overlay_path_trees(true, true, true), None);
    assert_eq!(overlay_path_trees(false, true, true), Some(true));
    // A sheathe with a clip, declined or played, leaves the trees; a clipless one follows `wanted` (0x007A5002 taken).
    assert_eq!(overlay_path_trees(true, false, false), None);
    assert_eq!(overlay_path_trees(true, true, false), None);
    assert_eq!(overlay_path_trees(false, false, false), Some(false));
}

/// 0x006A7FCA: the LookAt's bytes: the body (+0xA) stored 0 whatever it was (0x006A7FC7), the eyes and head (+8, +9) 0 in combat
/// and 1 out of it.
#[test]
fn set_combat_trees_sets_the_look_at_bytes_0x006a7fca() {
    let mut s = Switches::default();
    s.primary[2] = true;
    s.set_stance(true);
    assert_eq!(s.primary, [false, false, false]);
    s.set_stance(false);
    assert_eq!(s.primary, [true, true, false]);
}

/// 0x007A4FBD (a mode of 0 returns), 0x007A4FC8 (2 sheathes, any other mode draws), 0x007A4FDD (weapons already as asked),
/// 0x007A509F (the combat flag already as asked returns), 0x007A50CC (a weapon set that is not none returns, else
/// `SetCombatTrees(wanted)`).
#[test]
fn set_weapon_state_as_asked_0x007a509f() {
    assert_eq!(weapon_state_wanted(0), None);
    assert_eq!(weapon_state_wanted(1), Some(true));
    assert_eq!(weapon_state_wanted(2), Some(false));
    assert_eq!(weapon_state_wanted(3), Some(true));
    assert_eq!(as_asked_trees(true, true, false), None);
    assert_eq!(as_asked_trees(false, true, true), None);
    assert_eq!(as_asked_trees(false, true, false), Some(true));
    assert_eq!(as_asked_trees(true, false, false), Some(false));
}
