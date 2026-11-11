//! When a finished animation takes the combat trees away (`CCCreature::FadeOutFinishedAnimation` 0x006AA8F0): the
//! combat trees give a creature its combat speed (`Game_CbtSpeed`) and stance, so a draw that dropped them would leave an
//! attacker walking its approach at the exploring walk (#437: the hero ordered to attack a wolf 45 m off crept in at 1.5 m/s
//! where vanilla's goes at 4.6).

use paragon_core::performing::{UNEQUIP_ROW, finished_animation_ends_stance};

/// The draw on the move (`SetWeaponState` 0x007A4F90 with its overlay, row 108 `equip`) ending leaves the combat trees on,
/// whatever the weapons' bytes say; only the sheathe's 109 `unequip` (0x6D) ends them, and only out of combat (combat state
/// not 1, `IsInCombat` 0x006A2580) with the weapons sheathed.
#[test]
fn fade_out_finished_animation_drops_the_combat_trees_only_for_a_finished_sheathe() {
    const EQUIP_ROW: i32 = 108;
    for drawn in [false, true] {
        for state in [0, 1, 2] {
            assert!(
                !finished_animation_ends_stance(EQUIP_ROW, state, drawn),
                "a finished draw keeps the trees (state {state}, drawn {drawn})"
            );
        }
    }
    assert!(finished_animation_ends_stance(UNEQUIP_ROW, 0, false));
    assert!(
        !finished_animation_ends_stance(UNEQUIP_ROW, 1, false),
        "in combat the trees stay"
    );
    assert!(
        !finished_animation_ends_stance(UNEQUIP_ROW, 0, true),
        "weapons still out, the trees stay"
    );
}

/// `SetCombatTrees` replays the animation playing only where the name of the tree its clip is found in changed, compared
/// without case (0x006A82DA), and with a ModelTree or CombatModelTree empty leaves the trees as they were: no change, no replay.
#[test]
fn set_combat_trees_replays_only_for_a_changed_tree_0x006a82da() {
    use paragon_core::animation::trees::{AppearanceTrees, TreeSet};
    use paragon_core::performing::combat_trees_replay;
    assert!(!combat_trees_replay(Some("Humanoid"), Some("humanoid")));
    assert!(combat_trees_replay(Some("humanoid"), Some("combat_humanoid")));
    assert!(!combat_trees_replay(None, None));
    let full = AppearanceTrees {
        model: "humanoid.anb".into(),
        combat_model: "combat_humanoid.anb".into(),
        ..AppearanceTrees::default()
    };
    let mut set = TreeSet::for_appearance(&full, false, &|_| false);
    let before: Vec<String> = set.names().map(str::to_owned).collect();
    let no_combat_tree = AppearanceTrees {
        combat_model: String::new(),
        ..full
    };
    set.set_combat_trees(true, &no_combat_tree, &[]);
    assert_eq!(set.names().map(str::to_owned).collect::<Vec<_>>(), before);
}
