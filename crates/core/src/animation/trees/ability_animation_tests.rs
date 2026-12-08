//! The contracts of the ability chain's animation functions: `CCCreature::SetCombatTrees` (0x006A7F30),
//! `CSSubActionHandler::SetWeaponState` (0x007A4F90), through core's public API.

use super::tests::set as set_of;
use crate::animation::body_overlay::{Slot0, slot0_weight, slot1_weight};
use crate::animation::look_at::Switches;
use crate::animation::trees::{APPLY, AppearanceTrees, TreeSet};
use crate::game::performing::combat_trees_replay;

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

/// 0x006A8171 (the swap, on or off), 0x006A818B and 0x006A8194 (off: the ModelTree then the ambient tree first),
/// 0x006A81BC (on: the ambient tree last) and 0x006A823C (on: each active mode's BlendTree first): the order the
/// trees are searched in. On, the CombatModelTree takes the ModelTree's place at the front; off, the ModelTree and
/// the ambient tree are in front.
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

/// 0x00A5E090 (`SwapTreesIfOutOfOrder`) and 0x00A60980 (`MoveTreeBefore`), the primitives of the above: a swap only
/// where the second is first of the two, a move only where the tree is behind the one it goes before; a tree the
/// set lacks, nothing.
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

/// 0x006A82DA: the current animation is played again where the root tree of its clip changed, compared without
/// case; a tree that did not change (or an animation with no tree before and after) is not played again, 0x006A8113
/// and 0x006A827F reading a null name as empty. The replay's blend rate is 2.5 (0x006A8301, `Play(anim, 1.0, 2.5,
/// 1)`).
#[test]
fn set_combat_trees_replays_where_the_root_tree_changed_0x006a82da() {
    assert!(combat_trees_replay(Some("combat_humanoid"), Some("humanoid")));
    assert!(!combat_trees_replay(Some("Humanoid"), Some("humanoid")));
    // 0x006A8113 taken (null before), 0x006A827F not taken (null after): both empty.
    assert!(!combat_trees_replay(None, None));
    assert!(combat_trees_replay(None, Some("humanoid")));
}

/// 0x006A7FA8 and 0x006A7FB9: both body overlay slots are asked again at 3.0 after 0x006A7F97 (`SetCombatSpeed`
/// 0x00A631D0) with `CCCreature` +0xB29 (the combat flag it writes) set, which gives each 0: a woman in armour and
/// a man through slot 1 lose their overlay in combat.
#[test]
fn set_combat_trees_asks_the_body_overlay_again_0x006a7f97() {
    let armour = |combat_speed: bool| Slot0 {
        human_female: true,
        combat_speed,
        chest: Some(crate::animation::body_overlay::ChestItem {
            base_item: 12,
            has_overlay_tree: false,
        }),
        global_13: 0.1,
    };
    assert_eq!(slot0_weight(&armour(false)), 0.2);
    assert_eq!(slot0_weight(&armour(true)), 0.0);
    assert_eq!(slot1_weight(true, true, false, 0.2), 0.2);
    assert_eq!(slot1_weight(true, true, true, 0.2), 0.0);
}

/// `PlayOverlayAnimation` (0x00696B50, force 0): declined only while its own row's layer has weight (0x00696B99),
/// whatever the other row does; a clip that has not run yet has none.
#[test]
fn play_overlay_animation_0x00696b99_declines_only_its_own_row_with_weight() {
    use crate::game::performing::overlay_blocked;
    // Drawing: the draw's clip (108) under way and run a while declines a second draw.
    assert!(overlay_blocked(Some((108, 0.1)), true));
    // The sheathe's clip under way does not stop a draw, nor the draw's a sheathe.
    assert!(!overlay_blocked(Some((109, 0.1)), true));
    assert!(!overlay_blocked(Some((108, 0.1)), false));
    // Its layer starts at weight 0, and none under way is none.
    assert!(!overlay_blocked(Some((108, 0.0)), true));
    assert!(!overlay_blocked(None, true));
}

/// 0x006A7FCA: the LookAt's bytes: the body (+0xA) stored 0 whatever it was (0x006A7FC7), the eyes and head (+8,
/// +9) 0 in combat and 1 out of it.
#[test]
fn set_combat_trees_sets_the_look_at_bytes_0x006a7fca() {
    let mut s = Switches::default();
    s.primary[2] = true;
    s.set_parts_for_combat(true);
    assert_eq!(s.primary, [false, false, false]);
    s.set_parts_for_combat(false);
    assert_eq!(s.primary, [true, true, false]);
}

fn order(set: &TreeSet) -> Vec<String> {
    set.names().map(str::to_owned).collect()
}

fn trees(model: &str, combat_model: &str, ambient: &str) -> AppearanceTrees {
    AppearanceTrees {
        model: model.into(),
        combat_model: combat_model.into(),
        ambient: ambient.into(),
        ..AppearanceTrees::default()
    }
}

/// 0x006A7FA8 and 0x006A7FB9: the combat switch asks the overlay again at 3.0 (the float at 0x00AE7130), so the
/// weight the combat flag takes away fades at that rate, not at the 0.05 another ask fades at.
#[test]
fn set_combat_trees_fades_the_overlay_at_its_blend_0x006a7fa8() {
    use crate::animation::body_overlay::{BLEND, COMBAT_TREES_BLEND, OverlayAsks, Step};
    let settled = || {
        let mut o = OverlayAsks::default();
        assert_eq!(
            o.ask(0.2, 0.0, false, false),
            Step::Make {
                weight: 0.2,
                blend: BLEND
            }
        );
        o.clip_made(true, BLEND);
        o.step(100.0);
        assert!((o.weight() - 0.2).abs() < 1e-6);
        o
    };
    let mut combat = settled();
    combat.ask(0.0, 0.0, true, false);
    combat.step(0.05);
    let expected = 0.2 - COMBAT_TREES_BLEND * 0.05;
    assert!((combat.weight() - expected).abs() < 1e-5, "{}", combat.weight());
    // The same drop with no switch of the flag fades at the ordinary blend.
    let mut plain = settled();
    plain.ask(0.0, 0.0, false, false);
    plain.step(0.05);
    let expected = 0.2 - BLEND * 0.05;
    assert!((plain.weight() - expected).abs() < 1e-5, "{}", plain.weight());
}

/// 0x006A8049 and 0x006A8053: an appearance with no ModelTree, or no CombatModelTree, moves no tree on or off, its
/// AmbientOverride and modes included.
#[test]
fn set_combat_trees_moves_nothing_without_both_trees_0x006a8049() {
    let names = ["x", "humanoid", "combat_humanoid", "amb", "mode"];
    for a in [trees("", "combat_humanoid", "amb"), trees("humanoid", "", "amb")] {
        for on in [true, false] {
            let mut set = set_of(&names);
            set.set_combat_trees(on, &a, &["mode".into()]);
            assert_eq!(order(&set), names, "on {on}, {a:?}");
        }
    }
}

/// On: the two trees change places only where the ModelTree is first (0x006A81B3), the AmbientOverride goes last
/// where the row names one (0x006A81BC), then each mode's BlendTree goes first in the list's order, a mode with
/// none moving nothing (0x006A8200-0x006A825A).
#[test]
fn set_combat_trees_on_swaps_moves_the_ambient_last_and_the_modes_first_0x006a81b3() {
    let a = trees("humanoid", "combat_humanoid", "amb");
    let mut set = set_of(&["humanoid", "amb", "combat_humanoid", "x", "mode_a", "mode_b"]);
    set.set_combat_trees(true, &a, &["mode_a".into(), String::new(), "mode_b".into()]);
    assert_eq!(
        order(&set),
        ["mode_b", "mode_a", "combat_humanoid", "humanoid", "x", "amb"]
    );
    // Already in order, and no AmbientOverride named: nothing moves.
    let names = ["combat_humanoid", "amb", "humanoid", "x"];
    let mut set = set_of(&names);
    set.set_combat_trees(true, &trees("humanoid", "combat_humanoid", ""), &[]);
    assert_eq!(order(&set), names);
}

/// Off: the two trees change places only where the CombatModelTree is first (0x006A817D), the ModelTree goes first
/// (0x006A818B) and the AmbientOverride, where named, in front of it (0x006A819F); the modes are not moved.
#[test]
fn set_combat_trees_off_swaps_and_puts_the_model_and_ambient_first_0x006a817d() {
    let a = trees("humanoid", "combat_humanoid", "amb");
    let mut set = set_of(&["mode", "combat_humanoid", "x", "humanoid", "amb"]);
    set.set_combat_trees(false, &a, &["mode".into()]);
    assert_eq!(order(&set), ["amb", "humanoid", "mode", "x", "combat_humanoid"]);
    // No swap where the ModelTree is already before, and no AmbientOverride named.
    let mut set = set_of(&["x", "humanoid", "combat_humanoid", "amb"]);
    set.set_combat_trees(false, &trees("humanoid", "combat_humanoid", ""), &[]);
    assert_eq!(order(&set), ["humanoid", "x", "combat_humanoid", "amb"]);
}

/// The names are found with their `.anb` cut off (FUN_004C0F10 with 4, FUN_004C3F90) and without case; a tree the
/// set lacks moves nowhere.
#[test]
fn set_combat_trees_finds_trees_without_anb_or_case_0x006a8081() {
    let mut set = set_of(&["humanoid", "x", "combat_humanoid"]);
    let a = trees("Humanoid.ANB", "COMBAT_humanoid.anb", "absent.anb");
    set.set_combat_trees(true, &a, &["Missing.anb".into()]);
    assert_eq!(order(&set), ["combat_humanoid", "x", "humanoid"]);
    set.set_combat_trees(false, &a, &[]);
    assert_eq!(order(&set), ["humanoid", "x", "combat_humanoid"]);
}
