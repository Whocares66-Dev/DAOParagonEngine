//! GameModes::ClearType2EffectVisualsInArea (0x007F2FF0) on entry to dialogue and cutscene modes.

use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::{EffectData, TYPE_VISUAL_EFFECT};
use crate::gui::GameMode;
use crate::math::Vec3;
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A host whose placeable state rows offer the placeable's appearance as Action0 and nothing else.
struct Chests;
impl crate::world::game::Data for Chests {
    fn placeable_state(&self, appearance: i32, _: i32) -> Option<[i32; 7]> {
        Some([appearance, 0, 0, 0, 0, 0, 0])
    }
}

/// An effect of `kind`, its visual made (the row in engine int 2, `ApplyVisualEffect` 0x007A00A0) or not.
fn effect(id: i32, kind: i32, made: bool) -> EffectData {
    EffectData {
        id,
        kind,
        engine: DataArrays::from(Lists {
            ints: if made { vec![0, 0, 77] } else { Vec::new() },
            ..Default::default()
        }),
        visual: if made {
            crate::game::effects::Visual::Made
        } else {
            crate::game::effects::Visual::None
        },
        ..EffectData::default()
    }
}

/// A type 2 effect with its visual made.
fn shimmer(id: i32) -> EffectData {
    effect(id, 2, true)
}

/// A creature dead, interactive and with money to loot: its slot 0x94 (0x006BA840) answers true.
fn corpse(w: &mut World, area: u32) -> u32 {
    let c = w.add(ObjectType::Creature, "corpse", "corpse", area, Vec3::ZERO);
    w.set_dead_for_test(c, true);
    w.set_money(c, 5);
    c
}

/// A placeable whose primary action is `action`, holding `items` items.
fn chest(w: &mut World, area: u32, action: i32, items: usize) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.model_state_mut(p).unwrap().appearance = action;
    w.holdings_mut(p)
        .unwrap()
        .inventory
        .extend((0..items).map(|i| 1000 + i as u32));
    p
}

/// The frame host, holding the tables of [`Chests`].
struct WithChests;
impl crate::game_modes::game_mode_controller::FrameHost for WithChests {
    fn data(&self) -> &dyn crate::world::game::Data {
        &Chests
    }
}

/// `mode` entered by the controller's switch, its host holding the tables.
fn enter(w: &mut World, mode: GameMode) {
    w.ask_and_take_with(mode, true, &mut WithChests);
}

fn stopped(w: &World, o: u32) -> Vec<bool> {
    w.effects(o).unwrap().iter().map(|e| !e.visual.is_made()).collect()
}

/// CCCreature::ShouldShowInteractiveEffect (0x006BA840) requires a dead, interactive creature
/// with loot. RemoveVisualEffectKeep (0x007A0210) leaves the effect valid.
#[test]
fn dialogue_stops_the_shimmer_only_on_a_lootable_corpse() {
    for (dead, interactive, money, stop) in [
        (true, true, 5, true),
        (false, true, 5, false),
        (true, false, 5, false),
        (true, true, 0, false),
    ] {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 2, Vec3::ZERO);
        w.set_dead_for_test(c, dead);
        w.standing_mut(c).unwrap().interaction.interactive = interactive;
        w.set_money(c, money);
        *w.effects_mut(c).unwrap() = vec![shimmer(1)].into();
        enter(&mut w, GameMode::Dialog);
        let effects = w.effects(c).unwrap();
        assert_eq!(effects.len(), 1);
        assert!(!effects[0].invalid);
        assert_eq!(
            stopped(&w, c),
            [stop],
            "dead {dead}, interactive {interactive}, money {money}"
        );
        assert_eq!(w.visuals().stops(), if stop { vec![(c, 1, false)] } else { vec![] });
    }
}

/// CCPlaceable::ShouldShowInteractiveEffect (0x0074E940) requires items, interactivity,
/// and Unlock (3) or Open Inventory (11) as the primary action.
#[test]
fn dialogue_stops_the_shimmer_only_on_a_lootable_placeable() {
    for (action, items, interactive, stop) in [
        (3, 1, true, true),
        (11, 1, true, true),
        (3, 0, true, false),
        (3, 1, false, false),
        (1, 1, true, false),
    ] {
        let (mut w, area) = world();
        let p = chest(&mut w, area, action, items);
        w.standing_mut(p).unwrap().interaction.interactive = interactive;
        *w.effects_mut(p).unwrap() = vec![shimmer(1)].into();
        enter(&mut w, GameMode::Dialog);
        assert_eq!(
            stopped(&w, p),
            [stop],
            "action {action}, items {items}, interactive {interactive}"
        );
        assert!(!w.effects(p).unwrap()[0].invalid);
        assert_eq!(w.visuals().stops(), if stop { vec![(p, 1, false)] } else { vec![] });
    }
}

/// Any other class's slot 0x94 is `CCObject`'s `ReturnFalse` (0x005C5E80): an item keeps its type 2 visual and has
/// nothing asked of its holder.
#[test]
fn clear_type2_effect_visuals_in_area_0x007f2ff0_spares_an_object_of_another_class() {
    let (mut w, area) = world();
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    *w.effects_mut(item).unwrap() = vec![shimmer(1)].into();
    enter(&mut w, GameMode::Dialog);
    assert_eq!(stopped(&w, item), [false]);
    assert!(w.visuals().stops().is_empty());
}

/// ClearType2EffectVisualsInArea (0x007F2FF0) matches type 2. StopEffectVisualsMatching
/// (0x007A07F0) adds a validity check. Neither filter may stop the second effect from matching.
#[test]
fn dialogue_skips_other_types_and_invalid_effects_but_stops_the_next_shimmer() {
    for (kind, invalid) in [(TYPE_VISUAL_EFFECT, false), (2, true)] {
        let (mut w, area) = world();
        let c = corpse(&mut w, area);
        let p = chest(&mut w, area, 3, 1);
        for o in [c, p] {
            let mut first = effect(1, kind, true);
            first.invalid = invalid;
            *w.effects_mut(o).unwrap() = vec![first, shimmer(2)].into();
        }
        enter(&mut w, GameMode::Dialog);
        for o in [c, p] {
            assert_eq!(stopped(&w, o), [false, true], "kind {kind}, invalid {invalid}");
            assert!(w.visuals().stops().contains(&(o, 2, false)));
        }
        assert_eq!(w.visuals().stops().len(), 2);
    }
}

/// `RemoveVisualEffect` (0x007A0150) leaves an effect with no visual made alone (the handle's test at 0x007A0162):
/// nothing is marked and the host is handed no stop.
#[test]
fn clear_type2_effect_visuals_in_area_0x007f2ff0_hands_no_stop_for_a_visual_not_made() {
    let (mut w, area) = world();
    let c = corpse(&mut w, area);
    let p = chest(&mut w, area, 3, 1);
    for o in [c, p] {
        *w.effects_mut(o).unwrap() = vec![effect(1, 2, false)].into();
    }
    enter(&mut w, GameMode::Dialog);
    // Neither has a visual, before or after.
    assert_eq!(stopped(&w, c), [true]);
    assert_eq!(stopped(&w, p), [true]);
    assert!(w.visuals().stops().is_empty());
}

/// The list walked is the current area's (+0x690 of `CurrentArea` 0x005FE470, 0x007F3040 to 0x007F3045): an object
/// of another area keeps its type 2 visual.
#[test]
fn clear_type2_effect_visuals_in_area_0x007f2ff0_walks_the_current_area_alone() {
    let (mut w, area) = world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let far_corpse = corpse(&mut w, elsewhere);
    let far_chest = chest(&mut w, elsewhere, 3, 1);
    let near = corpse(&mut w, area);
    for o in [far_corpse, far_chest, near] {
        *w.effects_mut(o).unwrap() = vec![shimmer(1)].into();
    }
    enter(&mut w, GameMode::Dialog);
    assert_eq!(stopped(&w, far_corpse), [false]);
    assert_eq!(stopped(&w, far_chest), [false]);
    assert_eq!(stopped(&w, near), [true]);
}

/// The callers: dialogue mode's enter (0x0068FE40, CALL at 0x0068FED0) and the cutscene's (0x00692980, CALL at
/// 0x00692BFF) run it; explore's enter does not.
#[test]
fn clear_type2_effect_visuals_in_area_0x007f2ff0_runs_at_the_dialogues_and_the_cutscenes_enter() {
    for mode in [GameMode::Dialog, GameMode::Cutscene] {
        let (mut w, area) = world();
        let c = corpse(&mut w, area);
        let p = chest(&mut w, area, 3, 1);
        for o in [c, p] {
            *w.effects_mut(o).unwrap() = vec![shimmer(1)].into();
        }
        enter(&mut w, GameMode::Explore);
        assert_eq!(stopped(&w, c), [false], "explore's enter stops none");
        assert_eq!(stopped(&w, p), [false], "explore's enter stops none");
        enter(&mut w, mode);
        assert_eq!(stopped(&w, c), [true], "{mode:?}");
        assert_eq!(stopped(&w, p), [true], "{mode:?}");
    }
}
