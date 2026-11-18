//! The effects' requirements: a holder's effects suspended and resumed whole. The holder made inactive and active
//! (`CCObject::SetActive` 0x00698CD0), hidden and shown (`CCObject::SetVisible` 0x0069A950), a cutscene actor's hide and
//! show (`CCCreature::SetEffectsActive` 0x006A0F10), a creature's moves between areas
//! (`SetEquippedItemsEffectsActive` 0x006A00D0) and a load's placement ask the host to suspend or resume
//! (`World::effects_requests`, the host's drain: open item 4); the suspension is `RemoveAllEffects` 0x007A1710 (the
//! walk `RemoveAllEffectsKeep` 0x007A15E0), the resume `ApplyAllEffects` 0x007A17D0. What a resume plays of the top
//! effect's animation and gives back of a sync half is the execute-effect sub-action's and the sync pairs', in
//! `animation.rs`.

use super::*;

/// After a holder's effects are suspended or resumed, the effects holder shall immediately run APPLY_EFFECT for a later
/// apply and REMOVE_EFFECT for a later removal, the visual's stop played out. [RemoveAllEffects 0x007A1710 at
/// 0x007A172C and 0x007A1730, ApplyAllEffects 0x007A17D0 at 0x007A17EB]
#[test]
fn after_a_suspension_or_a_resume_the_holders_events_run_again() {
    // (case, what the host is asked)
    for (case, asked) in [
        ("after a suspension", HolderEffects::Remove),
        ("after a resume", HolderEffects::Apply),
    ] {
        let mut w = World::default();
        let c = drawn_creature(&mut w, "keeper");
        hold_started_visual(&mut w, c, SCRIPTED_TYPE, FIRST_ID);
        w.effects_requests.push((c, asked));
        assert!(requested(&mut w, None).is_empty(), "{case}: no event in the walk");
        w.visuals.forget_stops();
        let log = apply_kind(&mut w, None, c, SCRIPTED, DURATION_PERMANENT, 0.0);
        assert_eq!(log.first().map(String::as_str), Some(APPLY_EFFECT), "{case}: {log:?}");
        hold_started_visual(&mut w, c, SCRIPTED_TYPE, SECOND_ID);
        let log = remove_logged(&mut w, c, SECOND_ID);
        assert_eq!(
            log.first().map(String::as_str),
            Some(REMOVE_EFFECT_EVENT),
            "{case}: {log:?}"
        );
        assert_eq!(w.visuals.stops(), [(c, SECOND_ID, false)], "{case}: not at once");
    }
}

/// When the host suspends a holder's effects, the effects holder shall immediately stop each made visual and keep every
/// effect listed and valid, its death too, running no event. [RemoveAllEffects 0x007A1710; RemoveAllEffectsKeep
/// 0x007A15E0, callback RemoveEffectKeep 0x007A0C50 answering 3; RemoveVisualEffect 0x007A0150]
#[test]
fn a_suspension_stops_the_visuals_and_keeps_every_effect() {
    let mut w = World::default();
    let c = drawn_creature(&mut w, "keeper");
    hold_started_visual(&mut w, c, SCRIPTED_TYPE, FIRST_ID);
    hold_visual(&mut w, c, SECOND_ID);
    w.visuals.forget_stops();
    w.effects_requests.push((c, HolderEffects::Remove));
    assert!(requested(&mut w, None).is_empty(), "no event");
    assert_eq!(w.visuals.stops(), [(c, FIRST_ID, true), (c, SECOND_ID, true)]);
    assert_eq!(listed_ids(&w, c), [FIRST_ID, SECOND_ID]);
    assert_eq!(valid_ids(&w, c), [FIRST_ID, SECOND_ID]);
    assert!(w.get(c).unwrap().effects.iter().all(|e| !e.visual.is_made()));
    // An innate visual under a standing death: nothing to stop, nothing made, the death kept (`ApplyVisualEffect`
    // 0x007A00A0 under `HasTopDeathEffect` 0x0079F4A0).
    let mut w = World::default();
    let c = drawn_creature(&mut w, "keeper");
    let mut crust = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, FIRST_ID);
    crust.script.ints = vec![HELD_ROW];
    w.get_mut(c).unwrap().effects = vec![crust, held(TYPE_DEATH, DURATION_DEATH, 0, c, SECOND_ID)].into();
    w.effects_requests.push((c, HolderEffects::Remove));
    assert!(requested(&mut w, None).is_empty(), "under a death: no event");
    assert!(w.visuals.stops().is_empty() && w.visuals.shown().is_empty(), "under a death: nothing stopped or made");
    assert_eq!(valid_ids(&w, c), [FIRST_ID, SECOND_ID], "under a death: both kept");
}

/// When the host resumes a holder's effects, the effects holder shall immediately make each listed valid effect's
/// unmade visual, in list order, with no APPLY_EFFECT, leaving an invalid effect as it is. [ApplyAllEffects 0x007A17D0,
/// EffectsManager::ApplyAllEffects 0x007A1650, ApplyEffect 0x007A0E30 at 0x007A0E58]
#[test]
fn a_resume_makes_the_listed_visuals_in_order_with_no_event() {
    let mut w = World::default();
    let c = drawn_creature(&mut w, "keeper");
    let other = drawn_creature(&mut w, "keeper");
    let mut stale = held(1014, DURATION_PERMANENT, 0, c, 9);
    stale.invalid = true;
    let unmade = |id, row| {
        let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, id);
        e.script.ints = vec![row];
        e
    };
    w.get_mut(c).unwrap().effects = vec![
        unmade(3, 30),
        held(TYPE_ALPHA, DURATION_PERMANENT, 0, c, 2),
        stale.clone(),
        unmade(1, 10),
    ]
    .into();
    hold_visual(&mut w, other, 5);
    w.visuals.forget_shown();
    w.get_mut(c).unwrap().creature.timers.effects_dirty = false;
    w.effects_requests.push((c, HolderEffects::Apply));
    assert!(requested(&mut w, None).is_empty(), "no APPLY_EFFECT");
    assert_eq!(
        w.visuals.shown(),
        [(c, 3, 30), (c, 1, 10)],
        "the holder's own, in list order"
    );
    assert_eq!(listed_ids(&w, c), [3, 2, 9, 1], "every effect stays listed");
    assert_eq!(w.get(c).unwrap().effects[2], stale, "the invalid one as it was");
    assert!(
        w.get(c).unwrap().creature.timers.effects_dirty,
        "its effects marked changed (slot 0x34, 0x007A16C5)"
    );
}

/// After a holder's effects are resumed, the effects holder shall never make a visual it has made again, until a
/// suspension stops it. [ApplyVisualEffect 0x007A00A0, RemoveVisualEffect 0x007A0150]
#[test]
fn a_made_visual_is_made_again_only_after_a_suspension() {
    let mut w = World::default();
    let c = drawn_creature(&mut w, "");
    hold_visual(&mut w, c, FIRST_ID);
    assert_eq!(w.visuals.shown(), [(c, FIRST_ID, HELD_ROW)], "made at the add");
    w.visuals.forget_shown();
    w.effects_requests.push((c, HolderEffects::Apply));
    drain(&mut w);
    assert!(w.visuals.shown().is_empty(), "made already, not again");
    w.effects_requests.push((c, HolderEffects::Remove));
    drain(&mut w);
    w.effects_requests.push((c, HolderEffects::Apply));
    drain(&mut w);
    assert_eq!(
        w.visuals.shown(),
        [(c, FIRST_ID, HELD_ROW)],
        "made once more after the suspension"
    );
}

/// When a hidden object is shown, the effects holder shall make, at the host's drain, the visual of each effect whose
/// visual is not made, once; a show of an object shown makes none. [CCObject::SetVisible 0x0069A950, the holder's slot
/// 0x14 with 0 at 0x0069AA02]
#[test]
fn a_shown_objects_unmade_visuals_are_made_once() {
    use crate::world::objects::scene::set_visible;
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let mut vfx = EffectData {
        id: FIRST_ID,
        kind: TYPE_VISUAL_EFFECT,
        duration_type: DURATION_TEMPORARY,
        visual: Visual::None,
        ..EffectData::default()
    };
    vfx.script.ints = vec![HELD_ROW];
    w.get_mut(c).unwrap().effects.push(vfx);
    set_visible(&mut w, c, false, 0.0, 0.0);
    set_visible(&mut w, c, true, 0.0, 0.0);
    assert_eq!(
        w.effects_requests,
        [(c, HolderEffects::Apply)],
        "the show's apply asked of the host"
    );
    drain(&mut w);
    assert!(w.get(c).unwrap().effects[0].visual.is_made());
    assert_eq!(w.visuals.shown(), [(c, FIRST_ID, HELD_ROW)], "made once at the drain");
    w.visuals.forget_shown();
    set_visible(&mut w, c, true, 0.0, 0.0);
    drain(&mut w);
    assert!(w.visuals.shown().is_empty(), "shown as it was, nothing made");
}

/// When a cutscene hides or shows an actor, the effects holder shall suspend or resume, in this order: the actor's own
/// effects, then those of the items in its active set's slots 0 to 0x13 in slot order. [CCCreature::SetEffectsActive
/// 0x006A0F10]
#[test]
fn a_cutscene_actors_effects_follow_its_hide_and_show_then_its_items() {
    let mut w = World::default();
    let (c, a, b) = wearing_two(&mut w);
    let area = w.get(c).unwrap().area;
    let spare = w.add(ObjectType::Item, "s", "s", area, Vec3::ZERO);
    let beyond = w.add(ObjectType::Item, "t", "t", area, Vec3::ZERO);
    w.get_mut(c).unwrap().weapon_sets.insert((1, 0), spare);
    w.get_mut(c).unwrap().equipped.insert(0x14, beyond);
    hold_visual(&mut w, c, 4);
    hold_visual(&mut w, spare, 3);
    hold_visual(&mut w, beyond, 5);
    // (case, run, what the host is asked of each)
    for (case, run, what) in [
        ("a hide", false, HolderEffects::Remove),
        ("a show", true, HolderEffects::Apply),
    ] {
        w.visuals.forget_shown();
        set_effects_active(&mut w, c, run);
        assert_eq!(
            w.effects_requests,
            [(c, what), (a, what), (b, what)],
            "{case}: the empty slots skipped"
        );
        drain(&mut w);
        for holder in [c, a, b] {
            assert_eq!(stopped(&w, holder), !run, "{case}");
            assert_eq!(valid_ids(&w, holder).len(), 1, "{case}: kept");
        }
        assert!(
            !stopped(&w, spare) && !stopped(&w, beyond),
            "{case}: another set and slot 0x14 left running"
        );
    }
    assert_eq!(
        w.visuals.shown(),
        [(c, 4, HELD_ROW), (a, 1, HELD_ROW), (b, 2, HELD_ROW)]
    );
    let bare = drawn_creature(&mut w, "");
    for run in [false, true] {
        set_effects_active(&mut w, bare, run);
    }
    assert_eq!(
        w.effects_requests,
        [(bare, HolderEffects::Remove), (bare, HolderEffects::Apply)],
        "nothing worn"
    );
}

/// When a creature leaves its area or is placed in another, the effects holder shall immediately suspend or resume its
/// equipped items' effects in slot order, its own and another set's untouched. [SetEquippedItemsEffectsActive
/// 0x006A00D0]
#[test]
fn a_creatures_equipped_items_effects_follow_its_moves_between_areas() {
    let mut w = World::default();
    let (c, a, b) = wearing_two(&mut w);
    let area = w.get(c).unwrap().area;
    let spare = w.add(ObjectType::Item, "s", "s", area, Vec3::ZERO);
    w.get_mut(c).unwrap().weapon_sets.insert((1, 0), spare);
    hold_visual(&mut w, spare, 3);
    hold_visual(&mut w, c, 4);
    set_equipped_items_effects_active(&mut Functions::new(&mut w), c, false);
    assert!(stopped(&w, a) && stopped(&w, b), "suspended");
    assert_eq!(valid_ids(&w, a).len() + valid_ids(&w, b).len(), 2, "kept");
    assert!(
        !stopped(&w, spare) && !stopped(&w, c),
        "another set's and the creature's own left running"
    );
    w.visuals.forget_shown();
    set_equipped_items_effects_active(&mut Functions::new(&mut w), c, true);
    assert_eq!(
        w.visuals.shown(),
        [(a, 1, HELD_ROW), (b, 2, HELD_ROW)],
        "slot 1's item, then slot 4's"
    );
    // A creature's show asks the same of the host.
    request_equipped_items_effects_active(&mut w, c, false);
    assert_eq!(
        w.effects_requests,
        [(a, HolderEffects::Remove), (b, HolderEffects::Remove)]
    );
    // Nothing equipped: nothing done or asked.
    w.effects_requests.clear();
    let bare = drawn_creature(&mut w, "");
    hold_visual(&mut w, bare, 1);
    w.visuals.forget_shown();
    for active in [false, true] {
        set_equipped_items_effects_active(&mut Functions::new(&mut w), bare, active);
        request_equipped_items_effects_active(&mut w, bare, active);
    }
    assert!(w.effects_requests.is_empty() && w.visuals.shown().is_empty() && !stopped(&w, bare));
}

/// While a holder's effects are suspended, or an item's visual effects are being removed, the effects manager shall
/// tell the host to stop each visual at once, with no fade. [RemoveVisualEffect 0x007A0150: 0x007A0169;
/// RemoveAllEffects 0x007A1710: 0x007A171F; 0x006748B1, 0x00674953; SetEffectsActive 0x006A0F10]
#[test]
fn a_suspensions_stops_are_at_once() {
    // A suspension of a visual effect and of a scripted type's visual: no event, each effect kept listed and valid.
    for (name, kind) in [("a visual effect", VFX), ("a scripted type", SCRIPTED_TYPE)] {
        let mut w = World::default();
        let c = t::creature(&mut w, "keeper");
        if kind == VFX {
            t::hold_visual(&mut w, c, ID);
        } else {
            t::hold_started_visual(&mut w, c, kind, ID);
        }
        let mut scripts = table();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        f.remove_all_effects_keep(c);
        assert!(f.log.is_empty(), "{name}: no event: {:?}", f.log);
        assert_eq!(w.visuals.stops(), [(c, ID, true)], "{name}");
        let e = added(&w, c);
        assert!(!e.visual.is_made() && !e.invalid, "{name}: kept listed and valid");
    }

    // A cutscene actor's hide: its own and its items' pictures.
    let mut w = World::default();
    let (c, a, b) = t::wearing_two(&mut w);
    t::hold_visual(&mut w, c, 4);
    crate::game::effects::suspend::set_effects_active(&mut w, c, false);
    t::drain(&mut w);
    assert_eq!(
        w.visuals.stops(),
        [(c, 4, true), (a, 1, true), (b, 2, true)],
        "a cutscene's hide"
    );

    // An item's visual effect by its id, then all of them.
    let mut w = World::default();
    let item = t::item_holding_visuals(&mut w, &[1, 2]);
    Functions::new(&mut w).remove_item_visual_effects(item, Some(1));
    assert_eq!(w.visuals.stops(), [(item, 1, true)], "an item's by its id");
    w.visuals.forget_stops();
    Functions::new(&mut w).remove_item_visual_effects(item, None);
    assert_eq!(w.visuals.stops(), [(item, 2, true)], "all an item's");

    // A deactivation's stop with the holder's immediate byte held.
    let mut w = World::default();
    let c = t::creature(&mut w, "");
    t::hold_started_visual(&mut w, c, SCRIPTED_TYPE, ID);
    keeping(&mut Functions::new(&mut w), c, |f| stop_all_effect_visuals(f.world, c));
    assert_eq!(w.visuals.stops(), [(c, ID, true)], "the immediate byte held");
}

/// After a holder's suspension or an item's visual removal returns, the effects manager shall tell the host to stop a
/// visual removed later with its fade. [RemoveAllEffects 0x007A1710: 0x007A172C, 0x007A1730; 0x006748BE]
#[test]
fn after_a_suspension_a_stop_fades_again() {
    // A stop after the suspension and its resume.
    let mut w = World::default();
    let c = t::creature(&mut w, "");
    t::hold_visual(&mut w, c, ID);
    Functions::new(&mut w).remove_all_effects_keep(c);
    w.visuals.forget_stops();
    apply_all_effects(&mut Functions::new(&mut w), c, Notify::Quiet);
    stop_all_effect_visuals(&mut w, c);
    assert_eq!(w.visuals.stops(), [(c, ID, false)], "a stop after the suspension");

    // A removal after the suspension, which runs its REMOVE_EFFECT again.
    let mut w = World::default();
    let c = t::creature(&mut w, "keeper");
    t::hold_started_visual(&mut w, c, SCRIPTED_TYPE, ID);
    Functions::new(&mut w).remove_all_effects_keep(c);
    w.visuals.forget_stops();
    t::hold_started_visual(&mut w, c, SCRIPTED_TYPE, ID + 1);
    let log = t::remove_logged(&mut w, c, ID + 1);
    assert_eq!(
        log.first().map(String::as_str),
        Some(REMOVE_EFFECT_EVENT),
        "the events on again"
    );
    assert_eq!(
        w.visuals.stops(),
        [(c, ID + 1, false)],
        "a removal after the suspension"
    );

    // A script's removal of an item's effect after a visual removal.
    let mut w = World::default();
    let item = t::item_holding_visuals(&mut w, &[1, 2]);
    Functions::new(&mut w).remove_item_visual_effects(item, Some(1));
    w.visuals.forget_stops();
    Functions::new(&mut w).remove_effect(item, 2);
    assert_eq!(w.visuals.stops(), [(item, 2, false)], "an item's later removal");
}

/// A holder's effects set up for a deactivation.
type Setup = fn(&mut World, u32);

/// When a holder is made inactive, the effects holder shall immediately tell the host to stop, with its fade and once,
/// the made visual of each valid effect in list order, each effect kept listed and valid. [SetActive 0x00698CD0:
/// 0x00698E35; RemoveVisualEffects 0x006978C0; StopAllEffectVisuals 0x007A0750: 0x007A079E, 0x007A07CD]
#[test]
fn a_deactivated_holders_visuals_are_stopped() {
    let two_visual_effects: Setup = |w, c| {
        t::hold_visual(w, c, 1);
        t::hold_visual(w, c, 2);
    };
    let scripted: Setup = |w, c| t::hold_started_visual(w, c, SCRIPTED_TYPE, 1);
    let one_invalid: Setup = |w, c| {
        t::hold_started_visual(w, c, SCRIPTED_TYPE, 1);
        t::hold_started_visual(w, c, SCRIPTED_TYPE, 2);
        w.get_mut(c).unwrap().effects.with_invalid_mut()[0].invalid = true;
    };
    let none_made: Setup = |w, c| {
        let mut slow = t::held(TYPE_MOVEMENT_RATE, DURATION_PERMANENT, 0, c, 1);
        slow.engine.ints = vec![0, 0, ROW];
        let mut unmade = t::held(VFX, DURATION_PERMANENT, 0, c, 2);
        unmade.script.ints = vec![ROW];
        w.get_mut(c).unwrap().effects = vec![slow, unmade].into();
    };
    // (case, the holder's effects, the ids stopped)
    let cases: [(&str, Setup, &[i32]); 4] = [
        ("each visual effect's, in list order", two_visual_effects, &[1, 2]),
        ("a scripted type's, as a visual effect's", scripted, &[1]),
        ("an invalid effect is passed over", one_invalid, &[2]),
        (
            "no visual made, nothing stopped (a movement rate's row, an unmade one)",
            none_made,
            &[],
        ),
    ];
    for (name, setup, ids) in cases {
        let mut w = World::default();
        let c = t::creature(&mut w, "");
        setup(&mut w, c);
        let validity = |w: &World| -> Vec<bool> {
            let effects = w.get(c).unwrap().effects.with_invalid();
            effects.iter().map(|e| e.invalid).collect()
        };
        let before = validity(&w);
        w.set_active(c, false);
        let stops: Vec<(u32, i32, bool)> = ids.iter().map(|&id| (c, id, false)).collect();
        assert_eq!(w.visuals.stops(), stops, "{name}");
        assert_eq!(validity(&w), before, "{name}: every effect kept as it was");
        let effects = w.get(c).unwrap().effects.with_invalid();
        assert!(
            effects
                .iter()
                .filter(|e| ids.contains(&e.id))
                .all(|e| !e.visual.is_made()),
            "{name}"
        );
        w.set_active(c, false);
        assert_eq!(w.visuals.stops(), stops, "{name}: a second deactivation stops nothing");
    }
}

/// When an inactive holder is made active, the effects holder shall make again each stopped visual of its valid effects
/// once the host runs the holders' requests. [SetActive 0x00698CD0: 0x00698E22; ResumeEffects 0x006978F0;
/// StartEffectVisual 0x0079FC10]
#[test]
fn an_activated_holders_visuals_are_made_again() {
    // (case, the effect's type, the row shown)
    let cases = [
        ("a visual effect", VFX, ROW),
        ("a scripted type", SCRIPTED_TYPE, t::START_ROW),
    ];
    for (name, kind, row) in cases {
        let mut w = World::default();
        let c = t::creature(&mut w, "");
        if kind == VFX {
            t::hold_visual(&mut w, c, ID);
        } else {
            t::hold_started_visual(&mut w, c, kind, ID);
        }
        w.set_active(c, false);
        w.visuals.forget_shown();
        w.set_active(c, true);
        assert!(
            w.visuals.shown().is_empty(),
            "{name}: made at the host's run of the requests"
        );
        apply_requested_effects(&mut Functions::new(&mut w));
        assert_eq!(w.visuals.shown(), [(c, ID, row)], "{name}");
        let e = added(&w, c);
        assert!(e.visual.is_made() && !e.invalid, "{name}");
    }
    // An aborted conversation's resume of an active holder makes them alike.
    let mut w = World::default();
    let c = t::creature(&mut w, "");
    t::hold_started_visual(&mut w, c, SCRIPTED_TYPE, ID);
    stop_all_effect_visuals(&mut w, c);
    w.visuals.forget_shown();
    request_resume_effects(&mut w, c);
    t::drain(&mut w);
    assert_eq!(w.visuals.shown(), [(c, ID, t::START_ROW)], "a resume asked");
    // An object made active that already was asks nothing (0x00698DE9).
    w.visuals.forget_shown();
    w.set_active(c, true);
    assert!(w.effects_requests.is_empty(), "no change: nothing asked");
    t::drain(&mut w);
    assert!(w.visuals.shown().is_empty(), "no change: nothing made");
}

/// When a holder's effects are applied again, the effects manager shall immediately tell the host to show each stopped
/// visual and each scripted type's visual, but no visual effect's still made. [ApplyAllEffects 0x007A17D0;
/// ApplyVisualEffect 0x007A00A0: 0x007A00B4; StartEffectVisual 0x0079FC10; VfxManager::Place 0x0079EDC0]
#[test]
fn effects_applied_again_show_their_stopped_visuals() {
    // (case, the effect's type, its visual stopped first, the row shown again)
    let cases = [
        ("a stopped visual effect's", VFX, true, Some(ROW)),
        ("a visual effect's still made is not shown twice", VFX, false, None),
        ("a stopped scripted type's", SCRIPTED_TYPE, true, Some(t::START_ROW)),
        (
            "a scripted type's still made, for a host that lost it",
            SCRIPTED_TYPE,
            false,
            Some(t::START_ROW),
        ),
    ];
    for (name, kind, stopped, row) in cases {
        let mut w = World::default();
        let c = t::creature(&mut w, "");
        if kind == VFX {
            t::hold_visual(&mut w, c, ID);
        } else {
            t::hold_started_visual(&mut w, c, kind, ID);
        }
        if stopped {
            stop(&mut w, c, ID);
        }
        w.visuals.forget_shown();
        apply_all_effects(&mut Functions::new(&mut w), c, Notify::Quiet);
        let shown: Vec<(u32, i32, i32)> = row.map(|row| (c, ID, row)).into_iter().collect();
        assert_eq!(w.visuals.shown(), shown, "{name}");
        assert!(added(&w, c).visual.is_made(), "{name}");
    }
}

/// When an object's activity changes, the world shall immediately hand the host the change, and hand nothing when it is
/// set to what it is. [SetActive 0x00698CD0: 0x00698DE9; RemoveVisualEffects 0x006978C0: 0x006978D3]
#[test]
fn an_objects_change_of_activity_is_handed_to_the_host() {
    let mut w = World::default();
    let c = t::creature(&mut w, "");
    let other = t::creature(&mut w, "");
    w.get_mut(c).unwrap().active = true;
    w.set_active(c, true);
    assert!(w.pictures.activity.is_empty(), "set to what it is");
    w.set_active(c, false);
    assert_eq!(w.pictures.activity, [(c, false)], "made inactive");
    assert!(
        w.vfx_removals.is_empty(),
        "its client effects end at once, not as a destroyed object's"
    );
    assert_eq!(
        crate::rendering::lod_band::band(&w, c),
        Some(crate::world::objects::scene::DEACTIVATED_BAND),
        "handed the far band"
    );
    w.set_active(c, false);
    assert_eq!(w.pictures.activity, [(c, false)], "a second deactivation");
    w.set_active(c, true);
    assert_eq!(w.pictures.activity, [(c, false), (c, true)], "made active");
    assert!(
        !w.pictures.activity.iter().any(|&(o, _)| o == other),
        "another object's left alone"
    );
}

/// When a holder's effects are removed and kept, the effects manager shall immediately run each valid one's remove
/// handler, keep it listed and valid, and tell the holder its effects changed if it held any. [`RemoveAllEffectsKeep`
/// 0x007A15E0 with `RemoveEffectKeep` 0x007A0C50: CMP at 0x007A0C64, CALL EDX at 0x007A0C70]
#[test]
fn a_kept_removal_runs_each_handler_and_keeps_the_effects() {
    // (case, the alphas' validity, the list after, the fade after, the holder told)
    let cases: [(&str, &[bool], &[(i32, bool)], f32, bool); 3] = [
        ("one effect: its handler runs", &[true], &[(1, true)], 1.0, true),
        (
            "two effects: the holder told",
            &[true, true],
            &[(1, true), (2, true)],
            0.5,
            true,
        ),
        ("no effect: the holder not told", &[], &[], 0.5, false),
    ];
    for (case, validity, after, fade, changed) in cases {
        let (mut w, c) = alphas(validity);
        Functions::new(&mut w).remove_all_effects_keep(c);
        let o = w.get(c).unwrap();
        assert_eq!(ids_valid(&w, c), after, "{case}");
        assert_eq!(
            (o.fade_scale, o.creature.timers.effects_dirty),
            (fade, changed),
            "{case}"
        );
    }
}

/// When a holder's effects are removed and kept, the effects manager shall immediately stop the visual of each effect
/// of type 2, 4, 5 or 8, and of no effect of type 6, 9, 10 or 11. [`InitHandlerTables` 0x007A1820: 0x007A187A,
/// 0x007A188D, 0x007A18A0, 0x007A18D9, 0x007A18B3; `RemoveVisualEffect` 0x007A0150; `RemoveAreaOfEffect` 0x007A0520,
/// `RemoveParalyze` 0x007A05F0]
#[test]
fn a_kept_removal_stops_the_visuals_of_the_types_that_show_one() {
    let paralyze = crate::game::effects::animation::TYPE_PARALYZE;
    // (case, the type, its visual stopped)
    let cases = [
        ("the interactive marker", 2, true),
        ("a visual effect", TYPE_VISUAL_EFFECT, true),
        ("an area of effect", TYPE_AOE, true),
        ("a paralysis", paralyze, true),
        ("a camera shake", TYPE_CAMERA_SHAKE, false),
        ("a movement rate", TYPE_MOVEMENT_RATE, false),
        ("an alpha", TYPE_ALPHA, false),
        ("a movement rate debuff", TYPE_MOVEMENT_RATE_DEBUFF, false),
    ];
    for (case, kind, stopped) in cases {
        let mut w = World::default();
        let c = scripted_creature(&mut w, "");
        w.get_mut(c).unwrap().effects.push(listed_with_visual(kind, c, 1));
        Functions::new(&mut w).remove_all_effects_keep(c);
        let stops: Vec<(u32, i32, bool)> = if stopped { vec![(c, 1, true)] } else { vec![] };
        assert_eq!(w.visuals.stops(), stops, "{case}");
        let e = &w.get(c).unwrap().effects[0];
        assert_eq!((e.visual.is_made(), e.invalid), (!stopped, false), "{case}: kept valid");
    }
}

/// When a holder's effects are applied again with the events off, the effects holder shall immediately make again the
/// visual of each effect whose engine int 2 is above 0, with no APPLY_EFFECT. [`RaiseApplyEffect` 0x0079FE90: JZ at
/// 0x0079FED9, the visual's start at 0x007A0070; `ApplyAllEffects` 0x007A17D0]
#[test]
fn applying_again_quietly_makes_the_visuals_again_with_no_event() {
    let mut w = World::default();
    let c = scripted_creature(&mut w, "keeper");
    let d = scripted_creature(&mut w, "keeper");
    hold_scripted(&mut w, c, 10);
    hold_scripted(&mut w, d, 0);
    w.get_mut(d).unwrap().effects[0].engine.ints[2] = -5;
    w.visuals.forget_shown();
    let mut log = apply_all_logged(&mut w, c, Notify::Quiet);
    log.extend(apply_all_logged(&mut w, d, Notify::Quiet));
    assert!(log.is_empty(), "no event: {log:?}");
    let id = w.get(c).unwrap().effects[0].id;
    assert_eq!(w.visuals.shown(), [(c, id, 10)], "a row above 0 made again");
    assert_eq!(
        w.get(d).unwrap().effects[0].engine.ints.get(2),
        Some(&0),
        "a row below 0 written 0"
    );
}

/// If an engine-type effect is applied to an inactive holder, then the effects holder shall list it and run its
/// handler only when the holder's effects are applied again. [`ApplyEffect` 0x007A0E30: the handler only if slot 27
/// answers active]
#[test]
fn an_engine_effect_on_an_inactive_holder_waits_for_its_effects_applied_again() {
    let (mut w, c) = holder("");
    w.set_active(c, false);
    requested(&mut w, None);
    let e = made(&mut w, None, c, TYPE_MOVEMENT_RATE);
    let e = set(&mut w, c, SET_EFFECT_ENGINE_FLOAT, e, 1, Value::Float(1.5));
    apply(&mut w, None, c, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(listed(&w, c), [(TYPE_MOVEMENT_RATE, false)], "listed, valid");
    let speed = w.get(c).unwrap().creature.speed_multiplier;
    assert!(speed.is_none_or(|by| by == 1.0), "its handler has not run: {speed:?}");
    w.set_active(c, true);
    requested(&mut w, None);
    assert_eq!(
        w.get(c).unwrap().creature.speed_multiplier,
        Some(1.5),
        "run once active"
    );
}

/// When a holder's effects are applied again, the effects holder shall never start a temporary effect's time again,
/// nor show an innate visual under a standing death. [`ApplyAllEffects` 0x007A17D0; `ApplyVisualEffect` 0x007A00A0
/// answering 0 for an innate one under a death]
#[test]
fn a_resume_starts_no_effects_time_again_and_shows_no_innate_visual_under_a_death() {
    let (mut w, c) = holder("keeper");
    w.now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    w.now = 12.0;
    crate::game::effects::suspend::request_resume_effects(&mut w, c);
    assert!(requested(&mut w, None).is_empty());
    w.now = 14.9;
    assert!(update(&mut w, None, c).is_empty());
    w.now = 15.0;
    assert_eq!(
        update(&mut w, None, c)[0],
        REMOVE_EFFECT_EVENT,
        "five seconds from its add"
    );

    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    write_health(&mut w, c, 0.0);
    w.visuals.forget_shown();
    crate::game::effects::suspend::request_resume_effects(&mut w, c);
    requested(&mut w, None);
    assert!(
        w.visuals.shown().iter().all(|v| v.2 != VISUAL),
        "{:?}",
        w.visuals.shown()
    );
    assert!(held_pictures(&w, c).is_empty());
}

/// When a loaded object is placed, the effects holder shall immediately apply its loaded effects, making their
/// visuals, with no APPLY_EFFECT. [`EffectList::Load` 0x00A64B10 fills the list; the placement's `ApplyAllEffects`
/// 0x007A17D0 called with 0]
#[test]
fn a_loaded_effect_raises_no_event_when_its_holders_placement_applies_it() {
    let (mut w, c) = holder("keeper");
    let mut loaded = EffectData {
        id: 7,
        kind: SCRIPTED,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    loaded.engine.ints = vec![0, 0, VISUAL];
    w.get_mut(c).unwrap().effects.push(loaded);
    crate::game::effects::suspend::request_resume_effects(&mut w, c);
    assert!(requested(&mut w, None).is_empty(), "no APPLY_EFFECT");
    assert_eq!(w.visuals.shown(), [(c, 7, VISUAL)], "applied all the same");
    assert_eq!(listed(&w, c), [(SCRIPTED, false)]);
}
