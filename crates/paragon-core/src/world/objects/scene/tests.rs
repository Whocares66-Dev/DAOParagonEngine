use super::*;
use crate::ai::ai_level::AI_CONTROLLED;
use crate::ai::ai_level::ai_level;
use crate::ai::ai_level::for_script_set_ai_level;
use crate::game::effects::{DURATION_PERMANENT, EffectData, TYPE_VISUAL_EFFECT, Visual};
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// `ClientAIMaster::Update` (0x0064A2D0) flushes the fades' removals after its walk (`FlushDeferredRemovals`
/// 0x00649C80): the survivors keep their order, whatever the ids, and a fade puts nothing on the list.
#[test]
fn a_frames_fade_ends_leave_the_survivors_in_their_order() {
    let mut w = World::default();
    let area = w.place(w.hero()).unwrap().area;
    let made: Vec<u32> = [900, 700, 800, 750]
        .into_iter()
        .map(|id| w.add_as(Some(id), ObjectType::Placeable, "", "", area, Vec3::ZERO))
        .collect();
    let listed = |w: &World| -> Vec<u32> {
        w.visible_order()
            .iter()
            .copied()
            .filter(|id| made.contains(id))
            .collect()
    };
    assert_eq!(listed(&w), made);
    for id in [900, 800] {
        let scene = &mut w.model_state_mut(id).unwrap().scene;
        scene.set_target(false);
        scene.alpha = 0.1;
    }
    tick_scene(&mut w, 0.1, 0.1);
    assert_eq!(listed(&w), made, "at nothing: still listed until the next update");
    tick_scene(&mut w, 0.1, 0.1);
    assert_eq!(listed(&w), [700, 750]);
}

/// Fixture: the visual row of the item's visual effect.
const ITEM_VISUAL: i32 = 77;

/// `SetVisible` (slot 79) asked of `o` by a caller handed the game (no tables), with no frame's step.
fn visible(w: &mut World, o: u32, shown: bool) {
    set_visible(&mut crate::scripting::delivery::functions(w).game, o, shown, 0.0, 0.0);
}

/// When a creature is hidden or shown, its equipped items' effects shall be taken off at once (their visuals
/// stopped with no fade) or applied again (the visual made again), inside the call, after the creature's own apply;
/// a show of a creature shown asks nothing. [`CCCreature::SetVisible` 0x006AA890: `SetEquippedItemsEffectsActive`
/// 0x006A00D0, CALL at 0x006AA8D6; `CCObject::SetVisible` 0x0069A950: `ApplyAllEffects` at 0x0069AA02]
#[test]
fn hiding_and_showing_a_creature_takes_off_and_applies_its_equipped_items_effects_in_the_call() {
    let mut w = World::default();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "", here, Vec3::ZERO);
    w.holdings_mut(c).unwrap().equipped.insert(3, item);
    let mut vfx = EffectData {
        id: 1,
        kind: TYPE_VISUAL_EFFECT,
        duration_type: DURATION_PERMANENT,
        creator: item,
        visual: Visual::Made,
        ..EffectData::default()
    };
    vfx.script.set_ints(vec![ITEM_VISUAL]);
    w.effects_mut(item).unwrap().push(vfx);
    let made = |w: &World| w.effects(item).unwrap()[0].visual.is_made();
    visible(&mut w, c, false);
    assert_eq!(w.visuals().stops(), [(item, 1, true)], "the hide: stopped at once");
    assert!(!made(&w));
    w.creature_mut(c).unwrap().timers.effects_dirty = false;
    visible(&mut w, c, true);
    assert!(
        w.creature(c).unwrap().timers.effects_dirty,
        "the show: the creature's own applied again (slot 0x34)"
    );
    assert!(made(&w), "the show: the item's visual made again");
    assert_eq!(w.visuals().shown(), [(item, 1, ITEM_VISUAL)]);
    w.visuals_mut().forget_shown();
    w.visuals_mut().forget_stops();
    visible(&mut w, c, true);
    assert!(
        w.visuals().shown().is_empty() && w.visuals().stops().is_empty(),
        "no change"
    );
}

/// What the rules stored in `o`'s throttle since the last look, taken
/// ([`crate::game::creature_throttle::ThrottleStore`]).
fn stored(w: &mut World, o: u32) -> Option<crate::game::creature_throttle::ThrottleStore> {
    w.remove_part::<crate::game::creature_throttle::ThrottleStore>(o)
}

/// A creature of the hero's area, shown as it starts, in a mode whose changes fade.
fn creature_in_explore() -> (World, u32) {
    let mut w = World::default();
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Explore);
    let here = w.place(w.hero()).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
    (w, c)
}

/// `CCCreature::SetVisible` (0x006AA890): an argument equal to the visible byte returns at once (`CMP
/// BL,[ESI+0x1AC]` / `JZ` at 0x006AA898): no throttle store, no equipped items' request, the byte +0xAA4 as it was,
/// shown or hidden alike.
#[test]
fn set_visible_0x006aa890_changes_nothing_when_the_visible_byte_is_as_asked() {
    let (mut w, c) = creature_in_explore();
    let item = w.add(ObjectType::Item, "i", "", w.place(c).unwrap().area, Vec3::ZERO);
    w.holdings_mut(c).unwrap().equipped.insert(3, item);
    w.effects_mut(item).unwrap().push(EffectData {
        id: 1,
        kind: TYPE_VISUAL_EFFECT,
        duration_type: DURATION_PERMANENT,
        visual: Visual::Made,
        ..EffectData::default()
    });
    visible(&mut w, c, true);
    assert!(stored(&mut w, c).is_none() && w.visuals().stops().is_empty());
    assert!(controller_drawn(&w, c));
    visible(&mut w, c, false);
    stored(&mut w, c);
    w.visuals_mut().forget_stops();
    visible(&mut w, c, false);
    assert!(stored(&mut w, c).is_none() && w.visuals().stops().is_empty());
    assert!(!controller_drawn(&w, c));
}

/// CCCreature::SetVisible (0x006AA890) runs CCObject::SetVisible (0x0069A950),
/// updates the AI level (0x006AA8CA) and sets the controller's drawn byte (0x006AA8E2).
/// OnAnimEvent (0x00A631F2) stops accepting clip events as soon as a hide starts.
#[test]
fn visibility_changes_update_ai_and_clip_events_even_during_a_fade() {
    let (mut w, c) = creature_in_explore();
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    w.set_dead_for_test(c, false);
    w.insert_model_level(c, 3);
    // Show once during a fade and once after it has ended.
    for (shown, finish_fade) in [(false, false), (true, false), (false, true), (true, false)] {
        for_script_set_ai_level(&mut w, c, AI_CONTROLLED);
        visible(&mut w, c, shown);
        // A living non-party creature in the controlled area has base 1 (0x006A53E0),
        // with no bonus for band 3 (0x007C49B0).
        assert_eq!(ai_level(&w, c), 1, "shown {shown}");
        assert_eq!(w.model_state(c).unwrap().scene.shown(), shown);
        assert_eq!(controller_drawn(&w, c), shown);
        assert_eq!(crate::ai::movement::on_anim_event(&w, c), shown);
        assert!(drawn(&w, c), "the model stays drawn while fading out");
        if finish_fade {
            tick_scene(&mut w, 1.0, 1.0);
            tick_scene(&mut w, 1.0, 1.0);
            assert!(!drawn(&w, c));
        }
    }
}

/// The byte +0xAA4 is `SetVisible`'s alone (0x006AA8E2): `SetVisibilityImmediate` (0x00695C20), which writes the
/// fade's state without `SetVisible`, leaves it; and a creature gone from the world has none.
#[test]
fn set_visible_0x006aa890_drawn_byte_is_not_moved_by_set_visibility_immediate() {
    let (mut w, c) = creature_in_explore();
    visible(&mut w, c, false);
    set_visibility_immediate(&mut w, c, true);
    assert!(!controller_drawn(&w, c), "not drawn: SetVisible has not shown it");
    let (mut w, d) = creature_in_explore();
    set_visibility_immediate(&mut w, d, false);
    assert!(controller_drawn(&w, d), "drawn: SetVisible has not hidden it");
    w.destroy(d);
    assert!(!controller_drawn(&w, d));
}

/// CCObject::UpdateFade (0x00695A90) unregisters only if the step starts at zero.
/// ClientAIMaster::Update (0x0064A2D0) visits this object once more before flushing removals.
#[test]
fn ecs_proof_zero_alpha_still_owes_the_last_client_update() {
    let mut w = World::default();
    let area = w.place(w.hero()).unwrap().area;
    let c = w.add(ObjectType::Creature, "fading", "", area, Vec3::ZERO);
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    set_visibility_target(&mut w, c, false);
    assert!(w.visible_order().contains(&c));
    tick_scene(&mut w, 0.5, 0.1);
    assert_eq!(draw_alpha(&w, c), 0.0);
    assert_eq!(w.client_secs(c, 0.1), Some(0.1));
    tick_scene(&mut w, 0.01, 0.01);
    assert!(!w.visible_order().contains(&c));
}

/// UpdateFade (0x00695A90) returns before touching the camera's SetFade
/// when state and target agree, even if the target changed twice this frame.
#[test]
fn a_settled_show_leaves_the_camera_fade_alone() {
    let mut w = World::default();
    let o = w.hero();
    set_visibility_immediate(&mut w, o, true);
    set_fade(&mut w, o, 0.25);
    set_visibility_target(&mut w, o, false);
    set_visibility_target(&mut w, o, true);
    tick_scene(&mut w, 0.1, 0.1);
    assert_eq!(scene_alpha(&w, o), 0.25);
    set_visibility_target(&mut w, o, false);
    tick_scene(&mut w, 0.1, 0.1);
    assert!(scene_alpha(&w, o) < 0.25);
}
