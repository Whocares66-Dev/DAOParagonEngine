//! The effects' requirements: a creature's models built again, its weapons' (`ReapplyGoreThreshold` 0x006B19B0) and its
//! whole model's (`CCCreature::BuildModel` 0x006BDC70), and the effects they suspend and resume.

use super::*;

/// A world whose hero wears an item in each hand slot (main hand, off hand, ranged ammunition), each with the ghost
/// mark.
fn three_hand_items() -> (World, u32, [u32; 3]) {
    let (mut w, creature, main) = armed();
    let area = w.get(creature).unwrap().area;
    let off = w.add(ObjectType::Item, "o", "o", area, Vec3::ZERO);
    let ammo = w.add(ObjectType::Item, "a", "a", area, Vec3::ZERO);
    let equipped = &mut w.get_mut(creature).unwrap().equipped;
    equipped.insert(crate::game::items::SLOT_OFFHAND, off);
    equipped.insert(crate::game::items::SLOT_RANGEDAMMO, ammo);
    let items = [main, off, ammo];
    let mut f = Functions::new(&mut w);
    for item in items {
        f.apply_ghost_vfx_to_item(item);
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
        let area = w.get(creature).unwrap().area;
        let worn = w.add(ObjectType::Item, "c", "c", area, Vec3::ZERO);
        w.get_mut(creature).unwrap().equipped.insert(5, worn);
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(worn);
        f.apply_ghost_vfx_to_item(creature);
        f.world.get_mut(creature).unwrap().active = active;
        f.world.visuals.forget_shown();
        f.world.visuals.forget_stops();
        reapply_hand_item_effects(&mut f, creature);
        let mark = |w: &World, item| valid_ids(w, item)[0];
        let at_once: Vec<_> = items.iter().map(|&item| (item, mark(f.world, item), true)).collect();
        assert_eq!(f.world.visuals.stops(), at_once, "{case}: each hand item's, at once");
        let made: Vec<_> = items
            .iter()
            .map(|&item| (item, mark(f.world, item), GHOST_VFX))
            .collect();
        assert_eq!(
            f.world.visuals.shown(),
            if active { made } else { Vec::new() },
            "{case}"
        );
        for item in items {
            assert_eq!(marks(f.world, item), [GHOST_ABILITY], "{case}: kept");
            assert_eq!(f.world.get(item).unwrap().effects[0].visual.is_made(), active, "{case}");
        }
        assert!(
            f.world.get(worn).unwrap().effects[0].visual.is_made(),
            "{case}: another slot's left"
        );
        let own = &f.world.get(creature).unwrap().effects;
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
    use crate::gui::GameMode::{Explore, Loading};
    let unmade = |holder| {
        let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, holder, FIRST_ID);
        e.script.ints = vec![HELD_ROW];
        e
    };
    // (case, the appearance changed, the game mode, the creature's and the item's visuals made)
    let cases = [
        ("the same appearance", false, Explore, false),
        ("a changed appearance", true, Explore, true),
        ("a changed appearance while loading", true, Loading, false),
    ];
    for (case, changed, mode, made) in cases {
        let mut w = World::default();
        let creature = w.hero();
        let area = w.get(creature).unwrap().area;
        // Worn outside the hand slots, so only the build's own resume reaches it.
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        w.get_mut(creature).unwrap().equipped.insert(5, item);
        w.get_mut(creature).unwrap().effects.push(unmade(creature));
        w.get_mut(item).unwrap().effects.push(unmade(item));
        w.game_mode_controller.set_mode_for_test(mode);
        crate::game::items::equipment::build_model(&mut Functions::new(&mut w), creature, changed);
        assert_eq!(
            w.get(creature).unwrap().effects[0].visual.is_made(),
            made,
            "{case}: the creature's"
        );
        assert_eq!(
            w.get(item).unwrap().effects[0].visual.is_made(),
            made,
            "{case}: the item's"
        );
    }
}

/// When a creature's model is built, the effects holder shall immediately resume its hand items' effects if its
/// appearance's CombatModelTree is combat_humanoid.anb and its ModelType is not S. [BuildModel 0x006BDC70: 0x006BDD55,
/// 0x006BDD57, 0x006BDD61]
#[test]
fn a_model_build_resumes_a_combat_humanoids_hand_items_unless_its_model_type_is_s() {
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
    // (case, the creature's apr_base row, its hand item's effects resumed)
    let cases = [
        ("a combat humanoid of model type P", 5, true),
        ("a combat humanoid of no model type", 6, true),
        ("another combat tree", 7, false),
        ("a combat humanoid of model type S, lowered", 8, false),
        ("row 0, model kind 1", 0, false),
    ];
    for (case, row, resumed) in cases {
        let (mut w, creature, item) = armed();
        w.get_mut(creature).unwrap().appearance = row;
        let mut f = Functions::new(&mut w);
        f.data = Some(&rows);
        f.apply_ghost_vfx_to_item(item);
        f.world.visuals.forget_shown();
        crate::game::items::equipment::build_model(&mut f, creature, false);
        assert_eq!(!f.world.visuals.shown().is_empty(), resumed, "{case}");
    }
}
