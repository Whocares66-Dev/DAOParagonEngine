//! The contracts of the ability chain's animation functions: `CCCreature::SetCombatTrees` (0x006A7F30), `CSSubActionHandler::SetWeaponState`
//! (0x007A4F90), through core's public API.

use paragon_core::animation::body_overlay::{COMBAT_TREES_BLEND, Slot0, slot0_weight, slot1_weight};
use paragon_core::animation::look_at::Switches;
use paragon_core::animation::trees::{APPLY, AppearanceTrees, TreeSet};
use paragon_core::performing::{
    COMBAT_TREES_REPLAY_BLEND, as_asked_trees, combat_trees_replay, overlay_path_trees, overlay_row,
    weapon_state_wanted,
};

/// The trees of a humanoid with an ambient override tree, built as `BuildModel` loads them (0x006BDC70).
fn humanoid() -> (AppearanceTrees, TreeSet) {
    let a = AppearanceTrees {
        model: "humanoid.anb".into(),
        ambient: "amb.anb".into(),
        movement: "movement.anb".into(),
        combat_model: "combat_humanoid.anb".into(),
        combat_move: "combat_movement.anb".into(),
        overlay: "humanoid_overlay.anb".into(),
        override_tree: String::new(),
    };
    let set = TreeSet::for_appearance(&a, false, &|_| false);
    (a, set)
}

/// 0x006A8171 (the swap, on or off), 0x006A818B and 0x006A8194 (off: the ModelTree then the ambient tree first), 0x006A81BC
/// (on: the ambient tree last) and 0x006A823C (on: each active mode's BlendTree first): the order the trees are searched in.
/// On, the CombatModelTree takes the ModelTree's place at the front; off, the ModelTree and the ambient tree are in front.
#[test]
fn set_combat_trees_orders_the_trees_0x006a8171() {
    let (a, mut set) = humanoid();
    let order = |set: &TreeSet| set.names().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(
        order(&set),
        [
            "humanoid",
            "amb",
            "movement",
            "combat_humanoid",
            "combat_movement",
            "humanoid_overlay"
        ]
    );
    set.set_combat_trees(true, &a, &[]);
    assert_eq!(
        order(&set),
        [
            "combat_humanoid",
            "movement",
            "humanoid",
            "combat_movement",
            "humanoid_overlay",
            "amb"
        ]
    );
    // A mode's tree is put first, over the combat trees; the last mode of the list is the very first.
    let mut modes = set.clone();
    modes.apply(APPLY, "mode_a.anb", None);
    modes.apply(APPLY, "mode_b.anb", None);
    modes.set_combat_trees(true, &a, &["mode_a.anb".into(), "mode_b.anb".into()]);
    assert_eq!(&order(&modes)[..3], ["mode_b", "mode_a", "combat_humanoid"]);
    // Off: the ModelTree and the ambient tree in front of everything, a mode's tree behind them (0x006A8194).
    modes.set_combat_trees(false, &a, &[]);
    assert_eq!(&order(&modes)[..4], ["amb", "humanoid", "mode_b", "mode_a"]);
    set.set_combat_trees(false, &a, &[]);
    assert_eq!(&order(&set)[..2], ["amb", "humanoid"]);
    // A creature whose appearance has no ModelTree or no CombatModelTree has no trees to move (0x006A8113).
    let before = order(&set);
    set.set_combat_trees(true, &AppearanceTrees::default(), &[]);
    assert_eq!(order(&set), before);
}

/// 0x00A5E090 (`SwapTreesIfOutOfOrder`) and 0x00A60980 (`MoveTreeBefore`), the primitives of the above: a swap only where the
/// second is first of the two, a move only where the tree is behind the one it goes before; a tree the set lacks, nothing.
#[test]
fn the_tree_list_moves_0x00a60980() {
    let mut set = TreeSet::default();
    for t in ["a", "b", "c", "d"] {
        set.add(t);
    }
    let order = |set: &TreeSet| set.names().map(str::to_owned).collect::<Vec<_>>();
    set.swap_trees_if_out_of_order("d", "a");
    assert_eq!(order(&set), ["d", "b", "c", "a"]);
    set.swap_trees_if_out_of_order("d", "a");
    assert_eq!(order(&set), ["d", "b", "c", "a"], "already in order");
    set.move_tree_before("a", "b");
    assert_eq!(order(&set), ["d", "a", "b", "c"]);
    set.move_tree_before("a", "c");
    assert_eq!(order(&set), ["d", "a", "b", "c"], "a is already before c");
    set.move_tree_before("zz", "b");
    set.move_tree_before("b", "zz");
    assert_eq!(order(&set), ["d", "a", "b", "c"]);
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

/// `PlayOverlayAnimation` (0x00696B50, force 0): declined only while its own row's layer has weight (0x00696B99), whatever the
/// other row does; a clip that has not run yet has none.
#[test]
fn play_overlay_animation_0x00696b99_declines_only_its_own_row_with_weight() {
    use paragon_core::performing::overlay_blocked;
    // Drawing: the draw's clip (108) under way and run a while declines a second draw.
    assert!(overlay_blocked(Some((108, 0.1)), true));
    // The sheathe's clip under way does not stop a draw, nor the draw's a sheathe.
    assert!(!overlay_blocked(Some((109, 0.1)), true));
    assert!(!overlay_blocked(Some((108, 0.1)), false));
    // Its layer starts at weight 0, and none under way is none.
    assert!(!overlay_blocked(Some((108, 0.0)), true));
    assert!(!overlay_blocked(None, true));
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
    s.set_parts_for_combat(true);
    assert_eq!(s.primary, [false, false, false]);
    s.set_parts_for_combat(false);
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
