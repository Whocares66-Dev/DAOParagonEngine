//! The effects' requirements: a creature's models built again, its weapons' (`ReapplyGoreThreshold` 0x006B19B0) and its
//! whole model's (`CCCreature::BuildModel` 0x006BDC70), and the effects they suspend and resume.

use super::*;
use crate::game::effects::hand_items::{GHOST_ABILITY, GHOST_VFX};
use crate::gui::GameMode;

/// A world whose hero wears an item in each hand slot (main hand, off hand, ranged ammunition), each with the ghost
/// mark.
fn three_hand_items() -> (World, u32, [u32; 3]) {
    let (mut w, creature, main) = armed();
    let area = area_of(&w, creature);
    let off = w.add(ObjectType::Item, "o", "o", area, Vec3::ZERO);
    let ammo = w.add(ObjectType::Item, "a", "a", area, Vec3::ZERO);
    let equipped = &mut w.holdings_mut(creature).unwrap().equipped;
    equipped.insert(crate::game::items::SLOT_OFFHAND, off);
    equipped.insert(crate::game::items::SLOT_RANGEDAMMO, ammo);
    let items = [main, off, ammo];
    for item in items {
        rule(&mut w, None, |f| {
            crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, item);
        });
    }
    (w, creature, items)
}

/// When a creature's weapon models are rebuilt, the effects holder shall immediately suspend its hand items' effects
/// and, for an active creature, resume them. [ReapplyGoreThreshold 0x006B19B0: 0x006B1A07, 0x006B1B92, 0x006B1BA2]
#[test]
fn a_weapon_model_rebuild_suspends_the_hand_items_and_resumes_an_active_creatures() {
    // (case, the creature active)
    for (case, active) in [("an active creature", true), ("an inactive creature", false)] {
        let (mut w, creature, items) = three_hand_items();
        let area = area_of(&w, creature);
        let worn = w.add(ObjectType::Item, "c", "c", area, Vec3::ZERO);
        w.holdings_mut(creature).unwrap().equipped.insert(5, worn);
        rule(&mut w, None, |f| {
            crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, worn);
            crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, creature);
        });
        w.activity_mut(creature).unwrap().active = active;
        w.visuals_mut().forget_shown();
        w.visuals_mut().forget_stops();
        rule(&mut w, None, |f| {
            crate::game::effects::hand_items::reapply_hand_item_effects(&mut f.game, creature);
        });
        let mark = |w: &World, item| valid_ids(w, item)[0];
        let at_once: Vec<_> = items.iter().map(|&item| (item, mark(&w, item), true)).collect();
        assert_eq!(w.visuals().stops(), at_once, "{case}: each hand item's, at once");
        let made: Vec<_> = items.iter().map(|&item| (item, mark(&w, item), GHOST_VFX)).collect();
        assert_eq!(w.visuals().shown(), if active { made } else { Vec::new() }, "{case}");
        for item in items {
            assert_eq!(marks(&w, item), [GHOST_ABILITY], "{case}: kept");
            assert_eq!(list_of(&w, item)[0].visual.is_made(), active, "{case}");
        }
        assert!(list_of(&w, worn)[0].visual.is_made(), "{case}: another slot's left");
        let own = &list_of(&w, creature);
        assert!(
            own.iter().all(|e| e.visual.is_made()),
            "{case}: the creature's own left"
        );
    }
}

/// When a creature's model is built for a changed appearance, the effects holder shall immediately resume the
/// creature's effects and its equipped items', except in the loading mode. [CCCreature::BuildModel 0x006BDC70:
/// 0x006BE004, 0x006BE09F, 0x006BE0AF, 0x006BE0F0]
#[test]
fn a_model_built_for_a_changed_appearance_resumes_the_creatures_and_items_effects() {
    struct Case {
        case: &'static str,
        changed: bool,
        mode: GameMode,
        made: bool,
    }

    use crate::gui::GameMode::{Explore, Loading};
    let unmade = |holder| {
        let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, holder, FIRST_ID);
        e.script.set_ints(vec![VISUAL]);
        e
    };
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "the same appearance", changed: false, mode: Explore, made: false },
        Case { case: "a changed appearance", changed: true, mode: Explore, made: true },
        Case { case: "a changed appearance while loading", changed: true, mode: Loading, made: false },
    ];
    for Case {
        case,
        changed,
        mode,
        made,
    } in cases
    {
        let mut w = World::default();
        let creature = w.hero();
        let area = area_of(&w, creature);
        // Worn outside the hand slots, so only the build's own resume reaches it.
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        w.holdings_mut(creature).unwrap().equipped.insert(5, item);
        w.effects_mut(creature).unwrap().push(unmade(creature));
        w.effects_mut(item).unwrap().push(unmade(item));
        w.game_mode_controller_mut().set_mode_for_test(mode);
        rule(&mut w, None, |f| {
            crate::game::items::equipment::build_model(&mut f.game, creature, changed);
        });
        assert_eq!(
            list_of(&w, creature)[0].visual.is_made(),
            made,
            "{case}: the creature's"
        );
        assert_eq!(list_of(&w, item)[0].visual.is_made(), made, "{case}: the item's");
    }
}

/// When a creature's model is built, the effects holder shall immediately resume its hand items' effects if its
/// appearance's CombatModelTree is combat_humanoid.anb and its ModelType is not S. [BuildModel 0x006BDC70: 0x006BDD55,
/// 0x006BDD57, 0x006BDD61]
#[test]
fn a_model_build_resumes_a_combat_humanoids_hand_items_unless_its_model_type_is_s() {
    struct Case {
        case: &'static str,
        row: i32,
        resumed: bool,
    }

    let cells = [
        (5, "CombatModelTree", "combat_humanoid.anb"),
        (5, "ModelType", "P"),
        (6, "CombatModelTree", "combat_humanoid.anb"),
        (7, "CombatModelTree", "c_wolf_combat.anb"),
        (7, "ModelType", "p"),
        (8, "CombatModelTree", "combat_humanoid.anb"),
        (8, "ModelType", "S"),
        (0, "CombatModelTree", "combat_humanoid.anb"),
        (0, "ModelType", "p"),
    ];
    let rows = cells.iter().fold(TableRows::default(), |t, &(row, column, value)| {
        t.text(crate::TABLE_APPEARANCE, column, row, value)
    });
    #[rustfmt::skip]
    let cases: [Case; 5] = [
        Case { case: "a combat humanoid of model type P", row: 5, resumed: true },
        Case { case: "a combat humanoid of no model type", row: 6, resumed: true },
        Case { case: "another combat tree", row: 7, resumed: false },
        Case { case: "a combat humanoid of model type S, lowered", row: 8, resumed: false },
        Case { case: "row 0, model kind 1", row: 0, resumed: false },
    ];
    for Case { case, row, resumed } in cases {
        let (mut w, creature, item) = armed();
        w.model_state_mut(creature).unwrap().appearance = row;
        rule(&mut w, Some(&rows), |f| {
            crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, item);
        });
        w.visuals_mut().forget_shown();
        rule(&mut w, Some(&rows), |f| {
            crate::game::items::equipment::build_model(&mut f.game, creature, false);
        });
        assert_eq!(!w.visuals().shown().is_empty(), resumed, "{case}");
    }
}
