//! An object shown and hidden: its fade toward its target, the client master's shown list,
//! the band pass's distances, and what a show asks of the object's effects.

use super::*;
use crate::gui::GameMode;

#[derive(Debug)]
struct Target {
    name: &'static str,
    kind: ObjectType,
    asked_shown: bool,
    someone_controlled: bool,
    alpha: f32,
}

/// When an object's fade is stepped, the object shall immediately take as its target 1 for an object asked shown and 0
/// for one asked hidden, but 1 for a creature asked hidden while nobody is controlled. [`CCObject::GetFadeTargetAlpha`
/// 0x00695A60: slot 0x10 at 0x00695A6C, `GetControlledCreature` 0x005D5CC0, `FLD1` 0x00695A7D, +0x18D at 0x00695A88]
#[test]
fn a_fade_goes_toward_1_shown_and_0_hidden_but_1_for_a_creature_with_nobody_controlled() {
    #[rustfmt::skip]
    let rows = [
        Target { name: "a creature shown", kind: ObjectType::Creature, asked_shown: true, someone_controlled: true, alpha: 1.0 },
        Target { name: "a placeable shown", kind: ObjectType::Placeable, asked_shown: true, someone_controlled: true, alpha: 1.0 },
        Target { name: "a creature hidden", kind: ObjectType::Creature, asked_shown: false, someone_controlled: true, alpha: 0.0 },
        Target { name: "a placeable hidden", kind: ObjectType::Placeable, asked_shown: false, someone_controlled: true, alpha: 0.0 },
        Target { name: "a creature hidden, nobody controlled", kind: ObjectType::Creature, asked_shown: false, someone_controlled: false, alpha: 1.0 },
        Target { name: "a creature shown, nobody controlled", kind: ObjectType::Creature, asked_shown: true, someone_controlled: false, alpha: 1.0 },
        Target { name: "a placeable hidden, nobody controlled", kind: ObjectType::Placeable, asked_shown: false, someone_controlled: false, alpha: 0.0 },
        Target { name: "a placeable shown, nobody controlled", kind: ObjectType::Placeable, asked_shown: true, someone_controlled: false, alpha: 1.0 },
    ];
    for row in rows {
        let (mut w, _) = fading_world();
        let here = area_of(&w, w.hero());
        let o = object(&mut w, here, row.kind, "o", Vec3::ZERO);
        if !row.someone_controlled {
            nobody_controlled(&mut w);
        }
        fade_toward(&mut w, o, row.asked_shown);
        assert_eq!(fade_target(&w, o), row.alpha, "{}", row.name);
        for _ in 0..3 {
            fade_frame(&mut w, 300);
        }
        assert_eq!(alpha(&w, o), row.alpha, "{}: where the fade ends", row.name);
    }
}

#[derive(Debug)]
struct Step {
    name: &'static str,
    /// The milliseconds of a hide's frames before the step, none for an object shown and whole.
    hidden_for: Option<u32>,
    /// Shown again before the step.
    shown_again: bool,
    /// The render seconds of the stepped frame.
    frame: f32,
    after: f32,
}

/// At each client update while an object's alpha is off its target, the object shall move it toward it by the frame's
/// whole ms over 500, rounded to a float once and held to 0..1. [`CCObject::UpdateFade` 0x00695A90: `GetAppliedFade`
/// 0x00695AA9, 0x00695AFD-0x00695B1C up, 0x00695B8B-0x00695BAE down, 0x00695BB2-0x00695BD7 held;
/// `EC::ITimer::GetDeltaMilliseconds` 0x004CB240]
#[test]
fn a_fade_moves_by_the_frames_whole_milliseconds_over_500() {
    #[rustfmt::skip]
    let rows = [
        Step { name: "a hide's first frame of 100 ms", hidden_for: Some(0), shown_again: false, frame: frame_of(100), after: 0.8 },
        Step { name: "a frame of 16.9 ms moves by 16", hidden_for: Some(0), shown_again: false, frame: 0.0169, after: 0.968 },
        Step { name: "a hide steps from where the fade stands", hidden_for: Some(100), shown_again: false, frame: frame_of(100), after: 0.6 },
        Step { name: "a show partway steps up from where it stands", hidden_for: Some(200), shown_again: true, frame: frame_of(100), after: 0.8 },
        Step { name: "a show past 1 is held to 1", hidden_for: Some(100), shown_again: true, frame: frame_of(300), after: 1.0 },
        Step { name: "a hide past 0 is held to 0", hidden_for: Some(450), shown_again: false, frame: frame_of(200), after: 0.0 },
        Step { name: "a frame of no millisecond moves nothing", hidden_for: Some(200), shown_again: true, frame: 0.0, after: 0.6 },
        Step { name: "an object shown and whole stays at 1", hidden_for: None, shown_again: false, frame: frame_of(100), after: 1.0 },
    ];
    for row in rows {
        let (mut w, p) = fading_world();
        if let Some(ms) = row.hidden_for {
            show(&mut w, p, false);
            fade_frame(&mut w, ms);
        }
        if row.shown_again {
            show(&mut w, p, true);
        }
        fade_frame_of(&mut w, row.frame, row.frame);
        assert_eq!(alpha(&w, p), row.after, "{}", row.name);
    }
    // Every millisecond count rounds the double difference once, not a sum of floats.
    for ms in 1..=300 {
        let (mut w, p) = fading_world();
        show(&mut w, p, false);
        fade_frame(&mut w, 100);
        fade_frame(&mut w, ms);
        // The first step stored 0.8 as a float. Measure the remaining time in ms before
        // converting back to alpha, so a premature float rounding of ms/500 is detectable.
        let remaining = f64::from(0.8_f32) * FADE_MS - f64::from(ms);
        assert_eq!(alpha(&w, p), (remaining / FADE_MS) as f32, "{ms} ms");
    }
    // The milliseconds are the seconds times the double 1000 truncated, not the float product: the largest float under
    // a whole millisecond's seconds moves by the millisecond before.
    for ms in 1..200u32 {
        let mut x = (f64::from(ms) / 1000.0) as f32;
        while f64::from(x) * 1000.0 >= f64::from(ms) {
            x = f32::from_bits(x.to_bits() - 1);
        }
        let (mut w, p) = fading_world();
        show(&mut w, p, false);
        fade_frame_of(&mut w, x, x);
        assert_eq!(alpha(&w, p), (501 - ms) as f32 / 500.0, "{x:e}");
    }
}

/// When an object is shown and is not on the client master's list, the client master shall immediately append it at the
/// list's end, behind every object listed before, once however often it is shown. [`ClientAIMaster::AddObject`
/// 0x00649BE0: push_back at 0x00649C10; `CCObject::SetVisible` 0x0069A950 calls it while +0x431 is clear, 0x0069A991]
#[test]
fn a_shown_object_is_appended_to_the_shown_list_once() {
    let (mut w, ids) = shown_placeables(2);
    let here = area_of(&w, w.hero());
    let p = object(&mut w, here, ObjectType::Placeable, "p", Vec3::ZERO);
    shown_at_once(&mut w, p, true);
    show(&mut w, p, true);
    assert_eq!(shown_list(&w, &[ids[0], ids[1], p]), [ids[0], ids[1], p]);
    for _ in 0..3 {
        show(&mut w, ids[0], true);
    }
    assert_eq!(
        shown_list(&w, &[ids[0], ids[1], p]),
        [ids[0], ids[1], p],
        "shown again while listed"
    );
    // Faded out (its alpha at 0, then the fade's end) and shown again: at the end, once, and later passes leave it
    // there.
    show(&mut w, ids[0], false);
    fade_frame(&mut w, 600);
    fade_frame(&mut w, 600);
    show(&mut w, ids[0], true);
    for _ in 0..3 {
        fade_frame(&mut w, 600);
    }
    assert_eq!(shown_list(&w, &[ids[0], ids[1], p]), [ids[1], p, ids[0]]);
}

/// When a script makes an object, the client master shall list it at its first show, not at its making, behind every
/// object listed before that show. [`CCObject::CCObject` 0x00699670 clears +0x1AC at 0x00699841 and +0x431 at
/// 0x006999CE; `CCObject::SetVisible` 0x0069A950 -> `AddObject` 0x00649BE0 at 0x0069A9A6]
#[test]
fn a_made_object_is_listed_at_its_first_show() {
    let (mut w, here) = creating_world();
    let made = create(
        &mut w,
        Some(&crate::test_support::EveryTemplate),
        Made::of(CREATURE_BIT, "hurlock"),
        spot(here),
    );
    assert!(!client_listed(&w, made), "made, not yet shown");
    assert_eq!(alpha(&w, made), 0.0, "out of the scene as the constructor leaves it");
    assert!(band_pass_asked(&w), "its activation asks the band pass");
    let later = object(&mut w, here, ObjectType::Placeable, "later", Vec3::ZERO);
    show_in_frame(&mut w, made, true, 0.1);
    assert_eq!(shown_list(&w, &[made, later]), [later, made]);
    assert!(
        alpha(&w, made) > 0.0 && alpha(&w, made) < 1.0,
        "fading in, not shown at once"
    );
    fade_frame(&mut w, 1000);
    assert_eq!(alpha(&w, made), 1.0);
}

/// `CCObject::UpdateFade` (0x00695A90) checks for the end of a hide before it subtracts
/// this frame's step. The next update enters the unregister branch, even for a zero delta.
#[test]
fn a_fade_unregisters_on_the_update_after_reaching_zero() {
    let (mut w, p) = fading_world();
    show(&mut w, p, false);
    fade_frame(&mut w, 600);
    assert_eq!(alpha(&w, p), 0.0);
    assert!(client_listed(&w, p) && in_scene(&w, p));
    fade_frame(&mut w, 0);
    assert!(!client_listed(&w, p) && !in_scene(&w, p));
}

/// `ClientAIMaster::Update` (0x0064A2D0) flushes deferred removals after its walk
/// (0x00649C80), keeping the relative order of all survivors.
#[test]
fn removing_multiple_faded_objects_preserves_the_other_entries() {
    let (mut w, ids) = shown_placeables(4);
    for &p in &[ids[0], ids[2]] {
        show(&mut w, p, false);
    }
    fade_frame(&mut w, 200);
    assert_eq!(shown_list(&w, &ids), ids, "still fading out: still listed");
    fade_frame(&mut w, 400);
    assert_eq!(shown_list(&w, &ids), ids, "at alpha 0: still listed");
    fade_frame(&mut w, 16);
    assert_eq!(
        shown_list(&w, &ids),
        [ids[1], ids[3]],
        "the first and a later one in one walk"
    );
    assert!(!in_scene(&w, ids[0]) && !in_scene(&w, ids[2]));
    assert!(client_listed(&w, ids[1]) && in_scene(&w, ids[1]));
    fade_frame(&mut w, 600);
    assert_eq!(
        shown_list(&w, &ids),
        [ids[1], ids[3]],
        "a later pass with nothing to flush changes nothing"
    );
}

/// If an object is hidden in a mode where hides do not fade, then the client master shall immediately take it off its
/// shown list, the others kept in order; an id it does not hold changes nothing. [`CCObject::SetVisible` 0x0069A950 at
/// 0x0069AA42 -> `ClientAIMaster::UnregisterObject` 0x00649C30 outside the pass, `JZ` at 0x00649C47; `ListRemoveValue`
/// 0x00745230]
#[test]
fn a_hide_that_does_not_fade_leaves_the_shown_list_inside_the_call() {
    let (mut w, ids) = shown_placeables(3);
    in_mode(&mut w, GameMode::Gui);
    show(&mut w, ids[1], false);
    assert_eq!(shown_list(&w, &ids), [ids[0], ids[2]]);
    show(&mut w, ids[0], false);
    destroyed(&mut w, ids[0]);
    assert_eq!(shown_list(&w, &ids), [ids[2]], "unlisted already, then destroyed");
}

#[derive(Debug)]
struct TargetSet {
    name: &'static str,
    /// The milliseconds of a hide's frames before the target is set, none for an object shown and whole.
    hidden_for: Option<u32>,
    to_shown: bool,
    after: f32,
}

/// When the engine sets an object's visibility target, the object shall move no alpha in the call and fade toward the
/// target from where it stands at the following client updates. [`CCObject::SetVisibilityTarget` 0x00695C00 writes
/// +0x18D alone at 0x00695C11; `UpdateFade` 0x00695A90; `OnAnimEventAnimationDone` 0x0074D200 sets it hidden for a dead
/// placeable removed when dead]
#[test]
fn a_visibility_target_moves_nothing_in_the_call_and_the_fade_follows_it() {
    #[rustfmt::skip]
    let rows = [
        TargetSet { name: "hidden, on an object shown and whole", hidden_for: None, to_shown: false, after: 0.9 },
        TargetSet { name: "shown, partway through a hide", hidden_for: Some(100), to_shown: true, after: 0.900_000_04 },
    ];
    for row in rows {
        let (mut w, p) = fading_world();
        if let Some(ms) = row.hidden_for {
            show(&mut w, p, false);
            fade_frame(&mut w, ms);
        }
        let from = alpha(&w, p);
        fade_toward(&mut w, p, row.to_shown);
        assert_eq!(alpha(&w, p), from, "{}: in the call", row.name);
        fade_frame(&mut w, 50);
        assert_eq!(alpha(&w, p), row.after, "{}", row.name);
    }
    // The target already held changes nothing: a settled fade stays as it was.
    let (mut w, p) = fading_world();
    show(&mut w, p, false);
    fade_frame(&mut w, 600);
    fade_frame(&mut w, 0);
    fade_toward(&mut w, p, false);
    assert!(!client_listed(&w, p) && !in_scene(&w, p));
}

/// `SetVisibilityTarget` (0x00695C00) only writes the target. An object already off
/// the list is skipped by `ClientAIMaster::Update` (0x0064A2D0) until `SetVisible` adds it.
#[test]
fn changing_the_fade_target_does_not_relist_an_object() {
    let (mut w, p) = fading_world();
    show(&mut w, p, false);
    fade_frame(&mut w, 1200);
    fade_frame(&mut w, 0);
    fade_toward(&mut w, p, true);
    assert_eq!(fade_target(&w, p), 1.0);
    assert_eq!(alpha(&w, p), 0.0);
    assert!(!client_listed(&w, p));
    fade_frame(&mut w, 50);
    assert_eq!(alpha(&w, p), 0.0);
}

/// `SetVisibilityImmediate` (0x00695C20) changes the fade only. Removal and scene
/// teardown belong to the calling `SetVisible` (0x0069A950), which was not called here.
#[test]
fn an_immediate_fade_to_zero_leaves_the_object_in_the_scene() {
    for kind in [ObjectType::Placeable, ObjectType::Creature] {
        let (mut w, _) = fading_world();
        let here = area_of(&w, w.hero());
        let o = object(&mut w, here, kind, "o", Vec3::ZERO);
        shown_at_once(&mut w, o, false);
        assert_eq!(alpha(&w, o), 0.0);
        assert!(in_scene(&w, o) && client_listed(&w, o), "{kind:?}");
    }
}

#[derive(Debug)]
struct AtOnce {
    name: &'static str,
    kind: ObjectType,
    /// The visibility target before the call, hidden partway through a fade.
    fading_out: bool,
    nobody: bool,
    shown: bool,
    alpha: f32,
}

/// When the engine shows or hides an object at once, the object shall immediately put its alpha at its fade target, the
/// fade settled, and hold it there at the following client updates. [`CCObject::SetVisibilityImmediate` 0x00695C20:
/// +0x18C and +0x18D 0x00695C3A-0x00695C4A, `GetFadeTargetAlpha` at 0x00695C53, `SetFade` at 0x00695C6E]
#[test]
fn a_show_or_hide_at_once_puts_the_alpha_at_the_target() {
    #[rustfmt::skip]
    let rows = [
        AtOnce { name: "a placeable hidden", kind: ObjectType::Placeable, fading_out: false, nobody: false, shown: false, alpha: 0.0 },
        AtOnce { name: "a creature hidden, someone controlled", kind: ObjectType::Creature, fading_out: false, nobody: false, shown: false, alpha: 0.0 },
        AtOnce { name: "a creature hidden, nobody controlled", kind: ObjectType::Creature, fading_out: false, nobody: true, shown: false, alpha: 1.0 },
        AtOnce { name: "a placeable hidden, nobody controlled", kind: ObjectType::Placeable, fading_out: false, nobody: true, shown: false, alpha: 0.0 },
        AtOnce { name: "a placeable shown partway through a hide", kind: ObjectType::Placeable, fading_out: true, nobody: false, shown: true, alpha: 1.0 },
    ];
    for row in rows {
        let (mut w, _) = fading_world();
        let here = area_of(&w, w.hero());
        let o = object(&mut w, here, row.kind, "o", Vec3::ZERO);
        if row.fading_out {
            fade_toward(&mut w, o, false);
            fade_frame(&mut w, 100);
        }
        if row.nobody {
            nobody_controlled(&mut w);
        }
        shown_at_once(&mut w, o, row.shown);
        assert_eq!(alpha(&w, o), row.alpha, "{}", row.name);
        assert_eq!(fade_target(&w, o), row.alpha, "{}: the target written too", row.name);
        if row.alpha > 0.0 {
            assert!(in_scene(&w, o), "{}", row.name);
        }
        for _ in 0..3 {
            fade_frame(&mut w, 100);
            assert_eq!(alpha(&w, o), row.alpha, "{}: held", row.name);
        }
    }
}

/// When an object is put at once at alpha 1, the object shall immediately store 1 as its fade, so a creature whose
/// corpse fade ended at 0 is drawn whole; put at 0, it shall store no fade of the corpse's.
/// [`CCObject::SetVisibilityImmediate` 0x00695C20 hands `SetFade` 0x00695060 the target's alpha, not its argument, at
/// 0x00695C6E]
#[test]
fn a_show_at_once_stores_the_whole_alpha_as_the_objects_fade() {
    let (mut w, _) = fading_world();
    let here = area_of(&w, w.hero());
    let c = object(&mut w, here, ObjectType::Creature, "c", Vec3::ZERO);
    corpse_faded_to(&mut w, c, Some(0.0));
    shown_at_once(&mut w, c, false);
    assert_eq!(corpse_fade(&w, c), Some(0.0), "a hide at 0 writes none of the corpse's");
    nobody_controlled(&mut w);
    shown_at_once(&mut w, c, false);
    assert_eq!(
        corpse_fade(&w, c),
        None,
        "nobody controlled: the target is 1, drawn whole"
    );
    let (mut w, _) = fading_world();
    let here = area_of(&w, w.hero());
    let c = object(&mut w, here, ObjectType::Creature, "c", Vec3::ZERO);
    corpse_faded_to(&mut w, c, Some(0.0));
    shown_at_once(&mut w, c, true);
    assert_eq!(corpse_fade(&w, c), None);
    assert_eq!(alpha(&w, c), 1.0);
    // A visibility target already held writes no fade: the corpse's own stands.
    let c = object(&mut w, here, ObjectType::Creature, "d", Vec3::ZERO);
    corpse_faded_to(&mut w, c, Some(0.5));
    fade_toward(&mut w, c, true);
    assert_eq!(corpse_fade(&w, c), Some(0.5));
}

/// When the camera asks an object's applied fade, the object shall immediately answer its alpha as it stands, unscaled
/// by its alpha effects, changing nothing, and 1 for an id of no object. [`CCObject::GetAppliedFade` 0x00695140;
/// `CameraRig::GetObjectFade` 0x006C2550: `FLD1` 0x006C2555, `JZ` 0x006C2568]
#[test]
fn the_applied_fade_is_the_alpha_as_it_stands() {
    let (mut w, p) = fading_world();
    alpha_effects_scale(&mut w, p, 0.5);
    assert_eq!(alpha(&w, p), 1.0, "the alpha effects' scale is not in it");
    show(&mut w, p, false);
    fade_frame(&mut w, 100);
    let partway = alpha(&w, p);
    assert_eq!(partway, 0.8);
    let (target, listed) = (fade_target(&w, p), client_listed(&w, p));
    assert_eq!(alpha(&w, p), partway, "asked twice");
    assert_eq!((fade_target(&w, p), client_listed(&w, p)), (target, listed));
    assert_eq!(alpha(&w, crate::scripting::value::OBJECT_INVALID), 1.0);
}

#[derive(Debug)]
struct Band {
    name: &'static str,
    kind: ObjectType,
    detail: i32,
    fights_the_party: bool,
    distance: f32,
    shown: bool,
}

/// When the band pass places an object, the object shall show it nearer than its show distance: the detail level's (30,
/// 35, 50, 60 m) for a creature, 60 m for a placeable or one fighting the party. [`LodManager::PutInBand` 0x006184E0,
/// `IsInParty` at 0x0061862D; `SetGraphicsDetailLevel` 0x00458EB0 at 0x00458FC0, 0x00458F81, 0x00458F54, 0x00458F20;
/// `g_objectShowDistance` 0x00BFD444]
#[test]
fn the_band_pass_shows_by_the_detail_levels_distance() {
    #[rustfmt::skip]
    let rows = [
        Band { name: "level 0 within 30 m", kind: ObjectType::Creature, detail: 0, fights_the_party: false, distance: 29.0, shown: true },
        Band { name: "level 0 past 30 m", kind: ObjectType::Creature, detail: 0, fights_the_party: false, distance: 31.0, shown: false },
        Band { name: "level 1 within 35 m", kind: ObjectType::Creature, detail: 1, fights_the_party: false, distance: 34.0, shown: true },
        Band { name: "level 1 past 35 m", kind: ObjectType::Creature, detail: 1, fights_the_party: false, distance: 36.0, shown: false },
        Band { name: "level 2 within 50 m", kind: ObjectType::Creature, detail: 2, fights_the_party: false, distance: 49.0, shown: true },
        Band { name: "level 2 past 50 m", kind: ObjectType::Creature, detail: 2, fights_the_party: false, distance: 51.0, shown: false },
        Band { name: "level 3 within 60 m", kind: ObjectType::Creature, detail: 3, fights_the_party: false, distance: 59.0, shown: true },
        Band { name: "level 3 past 60 m", kind: ObjectType::Creature, detail: 3, fights_the_party: false, distance: 61.0, shown: false },
        Band { name: "fighting the party, under 60 m", kind: ObjectType::Creature, detail: 0, fights_the_party: true, distance: 59.0, shown: true },
        Band { name: "fighting the party, past 60 m", kind: ObjectType::Creature, detail: 0, fights_the_party: true, distance: 61.0, shown: false },
        Band { name: "a placeable at level 0 under 60 m", kind: ObjectType::Placeable, detail: 0, fights_the_party: false, distance: 59.0, shown: true },
        Band { name: "a placeable at level 3 past 60 m", kind: ObjectType::Placeable, detail: 3, fights_the_party: false, distance: 61.0, shown: false },
    ];
    for row in rows {
        let mut w = bare_world();
        let hero = w.hero();
        let here = area_of(&w, hero);
        let o = object(&mut w, here, row.kind, "o", Vec3::ZERO);
        graphics_detail(&mut w, row.detail);
        if row.fights_the_party {
            fighting(&mut w, o, Some(hero));
        }
        assert_eq!(shown_at(&w, o, row.distance), row.shown, "{}", row.name);
    }
    // A fight between creatures of no party has no exception.
    let mut w = bare_world();
    let here = area_of(&w, w.hero());
    let a = object(&mut w, here, ObjectType::Creature, "a", Vec3::ZERO);
    let b = object(&mut w, here, ObjectType::Creature, "b", Vec3::ZERO);
    graphics_detail(&mut w, 0);
    fighting(&mut w, a, Some(b));
    fighting(&mut w, b, Some(a));
    assert!(!shown_at(&w, a, 40.0) && !shown_at(&w, b, 40.0));
}

#[derive(Debug)]
struct Away {
    name: &'static str,
    paused: bool,
    /// Game seconds of each of the frames, each 300 ms of render time.
    game_seconds: f32,
    away: f64,
}

/// When a hidden object's fade has ended (the update after its alpha reached 0), the object shall be out of the scene
/// and count the game time it stays out from then, none while the game is paused, its fade running on the render clock in a pause too. [`ClientAIMaster::Update`
/// 0x0064A2D0 and `UpdateObjectsPaused` 0x0064A100 both run `UpdateFade` 0x00695A90 on the render timer]
/// The time away is Paragon's animation clock correction for `wait_for_scene` in casts and swings.
#[test]
fn a_faded_out_object_counts_the_game_time_away_and_a_pause_counts_none() {
    #[rustfmt::skip]
    let rows = [
        Away { name: "running", paused: false, game_seconds: 0.3, away: 0.6 },
        Away { name: "paused", paused: true, game_seconds: 0.0, away: 0.0 },
    ];
    for row in rows {
        let mut w = bare_world();
        let here = area_of(&w, w.hero());
        let c = object(&mut w, here, ObjectType::Creature, "c", Vec3::ZERO);
        pause(&mut w, row.paused);
        show(&mut w, c, false);
        fade_frame_of(&mut w, 0.3, row.game_seconds);
        assert!(in_scene(&w, c), "{}: still fading", row.name);
        fade_frame_of(&mut w, 0.3, row.game_seconds);
        assert_eq!(alpha(&w, c), 0.0, "{}", row.name);
        fade_frame_of(&mut w, 0.0, 0.0);
        assert!(!in_scene(&w, c), "{}: the fade ended", row.name);
        for _ in 0..2 {
            fade_frame_of(&mut w, 0.3, row.game_seconds);
        }
        assert!(
            (time_away(&w, c) - row.away).abs() < 1e-4,
            "{}: {}",
            row.name,
            time_away(&w, c)
        );
        show(&mut w, c, true);
        assert!(in_scene(&w, c), "{}: shown again, in the scene at once", row.name);
    }
}

/// When a hidden object of an area is shown, the object shall apply its effects again inside the call, unless a
/// conversation or a cutscene holds it. [`CCObject::SetVisible` 0x0069A950: 0x0069A95F, the apply at 0x0069AA02,
/// `IsObjectInDialogOrCutscene` 0x005D5600]
#[test]
fn a_show_applies_the_effects_again_unless_a_scene_holds_the_object() {
    let (mut w, area) = world();
    let c = object(&mut w, area, ObjectType::Creature, "c", Vec3::ZERO);
    effects_marked(&mut w, c);
    show(&mut w, c, false);
    assert!(!effects_marked(&mut w, c), "a hide applies nothing");
    show(&mut w, c, true);
    assert!(effects_marked(&mut w, c), "applied again in the show");
    show(&mut w, c, true);
    assert!(!effects_marked(&mut w, c), "already shown");
    show(&mut w, c, false);
    held_by_scene(&mut w, c, GameMode::Cutscene);
    effects_marked(&mut w, c);
    show(&mut w, c, true);
    assert!(!effects_marked(&mut w, c), "held by the cutscene");
}

#[derive(Debug)]
struct Controlled {
    name: &'static str,
    kind: ObjectType,
    model_loaded: bool,
    active: bool,
    listed: bool,
}

/// Whenever a creature, or a placeable whose model has loaded, is active, the object shall hold it on the
/// scene-controlled list once; inactive, destroyed or of any other kind, off it. [`CCObject::SetSceneControlled`
/// 0x00698E50: the flag from 0x006C149C and 0x00752679, 0x00698E6A, 0x00698E86, 0x00698E9A, 0x00698EB9; `~CCObject` at
/// 0x0069A488]
#[test]
fn an_active_creature_or_loaded_placeable_is_scene_controlled() {
    // The placeables of `loaded` have their models loaded.
    let scene_controlled =
        |w: &World, loaded: &[u32]| crate::world::objects::scene::scene_controlled_list(w, |id| loaded.contains(&id));
    #[rustfmt::skip]
    let rows = [
        Controlled { name: "an active creature", kind: ObjectType::Creature, model_loaded: true, active: true, listed: true },
        Controlled { name: "an active placeable, its model loaded", kind: ObjectType::Placeable, model_loaded: true, active: true, listed: true },
        Controlled { name: "an active placeable, no model yet", kind: ObjectType::Placeable, model_loaded: false, active: true, listed: false },
        Controlled { name: "an inactive creature", kind: ObjectType::Creature, model_loaded: true, active: false, listed: false },
        Controlled { name: "an inactive placeable", kind: ObjectType::Placeable, model_loaded: true, active: false, listed: false },
        Controlled { name: "an active item", kind: ObjectType::Item, model_loaded: true, active: true, listed: false },
        Controlled { name: "an active trigger", kind: ObjectType::Trigger, model_loaded: true, active: true, listed: false },
    ];
    for row in rows {
        let (mut w, area) = world();
        let o = object(&mut w, area, row.kind, "o", Vec3::ZERO);
        active_byte(&mut w, o, row.active);
        let loaded: &[u32] = if row.model_loaded { &[o] } else { &[] };
        let listed = scene_controlled(&w, loaded);
        assert_eq!(
            listed.iter().filter(|&&x| x == o).count(),
            usize::from(row.listed),
            "{}",
            row.name
        );
    }
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    let p = object(&mut w, area, ObjectType::Placeable, "p", Vec3::ZERO);
    active_byte(&mut w, p, true);
    assert_eq!(scene_controlled(&w, &[p]), [c, p], "the inactive hero off it");
    destroyed(&mut w, c);
    assert_eq!(scene_controlled(&w, &[p]), [p]);
}
