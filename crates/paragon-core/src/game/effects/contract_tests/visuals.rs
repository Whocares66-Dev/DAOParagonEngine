//! The effects' requirements: the visual an effect shows. An effect is added as the effects manager adds one
//! (`EffectsManager::AddEffect` 0x007A1920, [`Functions::hold_effect`]) or as a script applies one; its holder is
//! updated, suspended, made inactive and active, and loaded as the area's root says; and what is read is what the host
//! is told (the visuals' orders: keep a row's visual, play an instant one once, stop one with or without its fade) and
//! what the host asks (the pictures a holder's graphics make, the covering visual, whether an object draws its
//! pictures), beside what a script and a save read of the effect.

use self::After::{Dropped, Lasts};
use self::Asked::{Coming, Going, Nothing};
use self::Mark::{Invalid, Shown, Unmade};
use self::Tree::{Impact, Lasting, NoFiles};
use super::*;
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::animation::{DEATH_PRIORITY, TYPE_PARALYZE};
use crate::game::effects::shimmer::{SHIMMER_ROW, TYPE_INTERACTIVE_MARKER};
use crate::game::effects::visuals::{
    HELD, INSTANT_VISUAL_LAST_LEVEL, Visual, covering_visual, draws_its_visuals, make_loaded, start_held_visual_effect,
    stop,
};
use crate::game::effects::{TYPE_VISUAL_EFFECT, stop_all_effect_visuals};
use crate::rendering::visual_effect::phases::{ClipLengths as VisualClips, Phase};

/// Fixture: the row of the visual effects table the effects here name.
const ROW: i32 = 77;
/// Fixture: the id of the effect a requirement adds.
const ID: i32 = 1;
/// Fixture: the id of the death effect a dead holder lists.
const DEATH_ID: i32 = 99;
/// Fixture: an added effect's duration, 10 s in the exe's milliseconds.
const DURATION_MS: i32 = 10_000;
/// The level of detail a holder with no model answers (`GetModelLodLevel` 0x00695DE0).
const NO_MODEL: i32 = -1;
/// Short names for the duration types and the two types that name their row in the script integer 0, for the tables.
const INSTANT: i32 = DURATION_INSTANT;
const TEMPORARY: i32 = DURATION_TEMPORARY;
const PERMANENT: i32 = DURATION_PERMANENT;
const INNATE: i32 = DURATION_INNATE;
const VFX: i32 = TYPE_VISUAL_EFFECT;
const MARKER: i32 = TYPE_INTERACTIVE_MARKER;

/// How a holder stands when an effect is added to it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stands {
    Near,
    /// Drawn at the last level of detail at which an instant effect's visual is made.
    AtTheLastLevel,
    /// Drawn at a level of detail past it.
    Far,
    /// With no model.
    NoModel,
    /// A valid death effect owns its animation (the list as a load leaves it).
    Dead,
    /// The death that owned its animation has ended and is still listed.
    DeathEnded,
}

/// A holder standing as given, its event script `script`, the LootShimmer option on.
fn standing(how: Stands, script: &str) -> (World, u32) {
    let (mut w, c) = holder(script);
    w.interface_mut().loot_shimmer = true;
    let level = match how {
        Stands::AtTheLastLevel => Some(INSTANT_VISUAL_LAST_LEVEL),
        Stands::Far => Some(INSTANT_VISUAL_LAST_LEVEL + 1),
        Stands::NoModel => Some(NO_MODEL),
        _ => None,
    };
    if let Some(level) = level {
        w.insert_model_level(c, level);
    }
    if matches!(how, Stands::Dead | Stands::DeathEnded) {
        let death = EffectData {
            id: DEATH_ID,
            kind: TYPE_DEATH,
            duration_type: DURATION_DEATH,
            priority: DEATH_PRIORITY,
            invalid: how == Stands::DeathEnded,
            ..EffectData::default()
        };
        *w.effects_mut(c).unwrap() = vec![death].into();
    }
    (w, c)
}

/// An effect of `kind` naming `row` where its type names it: a visual effect and a marker in the script integer 0, any
/// other type in its engine integer 2.
fn naming(kind: i32, duration_type: i32, row: i32) -> EffectData {
    let mut e = EffectData {
        id: ID,
        kind,
        duration_type,
        duration_ms: DURATION_MS,
        ..EffectData::default()
    };
    if kind == VFX || kind == MARKER {
        e.script.set_ints(vec![row]);
    } else {
        e.engine.set_ints(vec![0, 0, row]);
    }
    e
}

/// The effect with its visual held (engine integer [`HELD`] 1), as the conjure's use makes it.
fn with_visual_held(mut e: EffectData) -> EffectData {
    e.engine.set(HELD, 1);
    e
}

/// The row the effect's engine integer 2 names (what `EffectMatcher::VfxIs` and a save read), 0 for none.
fn engine_row(e: &EffectData) -> i32 {
    e.engine.ints().get(2).copied().unwrap_or(0)
}

/// What the host was told of visuals to make since it last took them.
#[derive(Debug, PartialEq)]
enum Told {
    Nothing,
    /// Keep the visual of this row.
    Keep(i32),
    /// Play an instant visual effect once.
    PlayOnce,
}

fn told(w: &World) -> Told {
    let shown = w.visuals().shown();
    match (shown.as_slice(), w.visuals().played_once().len()) {
        ([], 0) => Told::Nothing,
        ([(_, _, row)], 0) => Told::Keep(*row),
        ([], 1) => Told::PlayOnce,
        other => panic!("the host was told of {other:?}"),
    }
}

/// When an effect of type 4 or 2 is added to a holder, the effects manager shall immediately make its visual and tell
/// the host to keep it, or to play it once for an instant visual effect. [ApplyVisualEffect 0x007A00A0: 0x007A00EA,
/// 0x007A0119; ApplyInteractiveMarker 0x007A01A0]
#[test]
fn an_added_visual_effect_or_marker_has_its_visual_made() {
    struct Case {
        name: &'static str,
        how: Stands,
        kind: i32,
        duration_type: i32,
        host: Told,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a lasting visual effect's is kept", how: Stands::Near, kind: VFX, duration_type: PERMANENT, host: Told::Keep(ROW) },
        Case { name: "an instant one's is played once", how: Stands::Near, kind: VFX, duration_type: INSTANT, host: Told::PlayOnce },
        Case { name: "an instant one at the last level that shows one", how: Stands::AtTheLastLevel, kind: VFX, duration_type: INSTANT, host: Told::PlayOnce },
        Case { name: "an instant one on a holder with no model", how: Stands::NoModel, kind: VFX, duration_type: INSTANT, host: Told::PlayOnce },
        Case { name: "a lasting one however far off its holder is", how: Stands::Far, kind: VFX, duration_type: PERMANENT, host: Told::Keep(ROW) },
        Case { name: "a lasting one not innate on a dead holder", how: Stands::Dead, kind: VFX, duration_type: PERMANENT, host: Told::Keep(ROW) },
        Case { name: "an innate one once the death has ended", how: Stands::DeathEnded, kind: VFX, duration_type: INNATE, host: Told::Keep(ROW) },
        Case { name: "an innate marker on a dead holder", how: Stands::Dead, kind: MARKER, duration_type: INNATE, host: Told::Keep(SHIMMER_ROW) },
    ];
    for Case {
        name,
        how,
        kind,
        duration_type,
        host,
    } in cases
    {
        let (mut w, c) = standing(how, "");
        hand(&mut w, None, c, naming(kind, duration_type, ROW));
        let row = if kind == MARKER { SHIMMER_ROW } else { ROW };
        if host == Told::PlayOnce {
            let played = w.visuals().played_once();
            assert_eq!(
                (played[0].0, played[0].1.id),
                (c, ID),
                "{name}: the effect itself handed over"
            );
        }
        assert_eq!(told(&w), host, "{name}");
        let e = added(&w, c);
        assert!(!e.invalid && e.visual.is_made(), "{name}");
        assert_eq!(engine_row(&e), row, "{name}: the row in its engine integer 2");
        assert_eq!(e.script.objects(), [c], "{name}: its holder in its script object 0");
    }
}

/// When a held visual is added, the effects manager shall tell the host nothing until the conjure starts it, then tell
/// it once to keep it. [GetVisualParams 0x0079F540; CreateEffect 0x0079E8A0: 0x0079E9C9; StartHeldVisualEffect
/// 0x0079FD00; `StartHeldVisualCallback` 0x0079F3B0]
#[test]
fn a_held_visual_is_told_to_the_host_only_at_its_start() {
    // (case, the effect added)
    let cases = [
        ("a held visual effect", with_visual_held(naming(VFX, TEMPORARY, ROW))),
        (
            "a held scripted type's visual",
            with_visual_held(naming(SCRIPTED_TYPE, TEMPORARY, ROW)),
        ),
    ];
    for (name, e) in cases {
        let (mut w, c) = standing(Stands::Near, "");
        hand(&mut w, None, c, e);
        assert_eq!(told(&w), Told::Nothing, "{name}");
        assert!(held_pictures(&w, c).is_empty(), "{name}: nothing drawn");
        start_held_visual_effect(&mut w, c, ID);
        assert_eq!(told(&w), Told::Keep(ROW), "{name}: told at its start");
        assert_eq!(held_pictures(&w, c), [(ID, i64::from(ROW))], "{name}");
        start_held_visual_effect(&mut w, c, ID);
        assert_eq!(
            w.visuals().shown().len(),
            1,
            "{name}: a visual begun is not begun again"
        );
    }
    // Held is the engine integer 5 being 1: 0 or 2 is not held, and the visual is told at the add.
    for mode in [0, 2] {
        let (mut w, c) = standing(Stands::Near, "");
        let mut e = naming(VFX, TEMPORARY, ROW);
        e.engine.set(HELD, mode);
        hand(&mut w, None, c, e);
        assert_eq!(told(&w), Told::Keep(ROW), "held mode {mode}");
    }
}

/// When a held visual effect has begun, the effects manager shall fit its duration to its visual at its holder's next
/// update, but not a conjure's, whose engine flag 5 is 1. [AgeEffect 0x007A0B10: 0x007A0B55, 0x007A0B6C;
/// IsHeldOrNonVisualEffect 0x0079F380: 0x0079F38A; UseAbilityStart 0x00744775]
#[test]
fn a_held_visual_effect_is_fitted_once_begun_unless_a_conjures() {
    let files = Files(lasting());
    // An engine integer 5 of 1 (and a script integer 5 of 1) alone: it waits unstarted, and is fitted once begun.
    let (mut w, c) = standing(Stands::Near, "");
    let mut e = with_visual_held(naming(VFX, TEMPORARY, ROW));
    e.script.set_ints([e.script.ints(), &[0, 0, 0, 0, 1]].concat());
    hand(&mut w, None, c, e);
    update(&mut w, Some(&files), c);
    assert_eq!(added(&w, c).duration_ms, DURATION_MS, "it waits for its visual's start");
    start_held_visual_effect(&mut w, c, ID);
    update(&mut w, Some(&files), c);
    assert_eq!(
        added(&w, c).duration_ms,
        FADED_MS,
        "fitted once begun: the engine integer 5 keeps nothing"
    );

    // A conjure's visual effect, its engine flag 5 set by the use.
    let (mut w, c) = standing(Stands::Near, "");
    let id = rule(&mut w, None, |f| {
        crate::game::effects::engine_adds::add_conjure_effect(&mut f.game, c, ROW, 0, DURATION_MS)
    })
    .0;
    assert_eq!(told(&w), Told::Nothing, "the conjure's visual is held");
    start_held_visual_effect(&mut w, c, id);
    assert_eq!(told(&w), Told::Keep(ROW), "the conjure's start");
    update(&mut w, Some(&files), c);
    assert_eq!(
        find(&w, c, id).unwrap().duration_ms,
        DURATION_MS,
        "the conjure's duration is kept"
    );
}

/// While a valid death owns its holder's animation, the effects manager shall never make the visual of an innate visual
/// effect added, listed valid, until the death's removal makes it. [ApplyVisualEffect 0x007A00A0: 0x007A00C9,
/// 0x007A00CF (HasTopDeathEffect 0x0079F4A0), 0x007A00D6; AddEffect 0x007A1A20; EFFECTVISUALEFFECT 0x0065D300;
/// RemoveDeathEffectHandler 0x007A1410]
#[test]
fn an_innate_visual_effect_added_under_a_death_has_no_visual_until_its_removal() {
    // The death the creature's health reaching 0 made, the visual effects applied by a script, then the revive.
    const SECOND_VISUAL: i32 = 78;

    // A death effect listed, the visual effect added as the manager adds it.
    let (mut w, c) = standing(Stands::Dead, "");
    hand(&mut w, None, c, naming(VFX, INNATE, ROW));
    assert_eq!(told(&w), Told::Nothing, "a death listed");
    let e = added(&w, c);
    assert!(!e.invalid && !e.visual.is_made(), "a death listed");

    let rows = |w: &World| w.visuals().shown().iter().map(|v| v.2).collect::<Vec<_>>();
    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    assert_eq!(rows(&w), [VISUAL]);
    w.visuals_mut().forget_shown();
    write_health(&mut w, c, 0.0);
    assert!(held_pictures(&w, c).is_empty(), "the death stops the innate visual");
    w.visuals_mut()
        .take(|o| matches!(o, crate::game::effects::visuals::VisualOrder::Visual(_)));
    apply_visual(&mut w, c, SECOND_VISUAL, DURATION_INNATE);
    assert_eq!(told(&w), Told::Nothing, "the creature's own death");
    assert!(held_pictures(&w, c).is_empty(), "the creature's own death");
    let innate = list_of(&w, c).valid().filter(|e| e.kind == VFX).count();
    assert_eq!(innate, 2, "listed and valid all the same");
    write_health(&mut w, c, 20.0);
    assert_eq!(
        rows(&w),
        [VISUAL, SECOND_VISUAL],
        "the death's removal shows them again"
    );
    assert_eq!(held_pictures(&w, c).len(), 2);
}

/// If an instant effect of type 4 or 2 is added to a holder drawn above model level 2, then the effects manager shall
/// immediately list it invalid with no visual. [ShouldStartEffectVisual 0x007C4A60: 0x007C4A75; 0x007A00E4]
#[test]
fn an_instant_visual_on_a_holder_drawn_far_off_is_refused() {
    for (name, kind) in [("a visual effect", VFX), ("a marker", MARKER)] {
        let (mut w, c) = standing(Stands::Far, "");
        hand(&mut w, None, c, naming(kind, INSTANT, ROW));
        assert_eq!(told(&w), Told::Nothing, "{name}");
        let e = added(&w, c);
        assert!(e.invalid && !e.visual.is_made(), "{name}: refused");
        assert!(held_pictures(&w, c).is_empty(), "{name}");
    }
}

/// When a marker is added, the effects manager shall immediately write the shimmer's row 0x47B into its integer 0 and
/// make its visual only while the LootShimmer option is on. [ApplyInteractiveMarker 0x007A01A0: 0x007A01AC]
#[test]
fn an_added_marker_shows_the_shimmer_while_the_option_is_on() {
    struct Case {
        name: &'static str,
        option: bool,
        duration_type: i32,
        how: Stands,
        stands: bool,
        host: Told,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "with the option off it stands with no visual", option: false, duration_type: INNATE, how: Stands::Near, stands: true, host: Told::Nothing },
        Case { name: "with the option on its visual is kept", option: true, duration_type: INNATE, how: Stands::Near, stands: true, host: Told::Keep(SHIMMER_ROW) },
        Case { name: "with the option off no visual is asked, none refused", option: false, duration_type: INSTANT, how: Stands::Far, stands: true, host: Told::Nothing },
        Case { name: "with the option on a far instant one is refused", option: true, duration_type: INSTANT, how: Stands::Far, stands: false, host: Told::Nothing },
    ];
    for Case {
        name,
        option,
        duration_type,
        how,
        stands,
        host,
    } in cases
    {
        let (mut w, c) = standing(how, "");
        w.interface_mut().loot_shimmer = option;
        hand(&mut w, None, c, naming(MARKER, duration_type, ROW));
        let e = added(&w, c);
        assert_eq!(e.script.ints().first(), Some(&SHIMMER_ROW), "{name}: the shimmer's row");
        assert_eq!(!e.invalid, stands, "{name}");
        let made = host != Told::Nothing;
        assert_eq!(told(&w), host, "{name}");
        assert_eq!(
            engine_row(&e),
            if made { SHIMMER_ROW } else { 0 },
            "{name}: its engine row only where made"
        );
        assert_eq!(held_pictures(&w, c).is_empty(), !made, "{name}");
    }
}

/// When an effect of a scripted type or a paralysis naming a row above 0 in its engine integer 2 is added, the effects
/// manager shall immediately tell the host to keep that row's visual. [StartEffectVisual 0x0079FC10; RaiseApplyEffect
/// 0x007A0078; ApplyParalyze 0x007A05D7]
#[test]
fn an_effect_naming_a_row_in_its_engine_arguments_shows_it() {
    struct Case {
        name: &'static str,
        kind: i32,
        duration_type: i32,
        row: i32,
        how: Stands,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a lasting scripted effect", kind: SCRIPTED_TYPE, duration_type: PERMANENT, row: ROW, how: Stands::Near },
        Case { name: "a lasting one however far off its holder is", kind: SCRIPTED_TYPE, duration_type: TEMPORARY, row: ROW, how: Stands::Far },
        Case { name: "a row of 1 is a row", kind: SCRIPTED_TYPE, duration_type: PERMANENT, row: 1, how: Stands::Near },
        Case { name: "a temporary paralysis far off", kind: TYPE_PARALYZE, duration_type: TEMPORARY, row: ROW, how: Stands::Far },
        Case { name: "a dead holder's: the death test is the visual effect's", kind: SCRIPTED_TYPE, duration_type: INNATE, row: ROW, how: Stands::Dead },
    ];
    for Case {
        name,
        kind,
        duration_type,
        row,
        how,
    } in cases
    {
        let (mut w, c) = standing(how, "");
        hand(&mut w, None, c, naming(kind, duration_type, row));
        assert_eq!(told(&w), Told::Keep(row), "{name}");
        assert_eq!(engine_row(&added(&w, c)), row, "{name}");
        assert_eq!(held_pictures(&w, c), [(ID, i64::from(row))], "{name}");
    }
}

/// When an instant effect naming a visual row in its engine arguments is applied to a near holder, the effects
/// manager shall emit `Order::Show` for that row; at its first update, an impact-only visual plays out (no stop
/// order), whereas a lasting/non-impact-only visual is stopped so it does not outlive the dropped instant effect.
/// [StartEffectVisual 0x0079FC10; FitDurationToVisual 0x0079FA70 at 0x0079FBDC]
#[test]
fn an_instant_named_visual_effect_shows_its_visual_and_stops_non_impact_on_first_update() {
    for (name, kind) in [
        ("instant scripted effect", SCRIPTED_TYPE),
        ("instant paralysis", TYPE_PARALYZE),
    ] {
        // Impact-only visual: emitted at apply and allowed to play out when the instant effect drops.
        let impact = Files(impact_alone());
        let (mut w, c) = standing(Stands::Near, "");
        hand(&mut w, Some(&impact), c, naming(kind, INSTANT, ROW));
        assert_eq!(told(&w), Told::Keep(ROW), "{name}: impact-only shown at apply");
        assert!(added(&w, c).visual.is_made(), "{name}: visual marked made");
        w.visuals_mut().forget_shown();

        update(&mut w, Some(&impact), c);
        assert_eq!(after(&w, c), Dropped, "{name}: instant effect drops at first update");
        assert!(
            w.visuals().stops().is_empty(),
            "{name}: impact-only visual plays out without a stop order"
        );

        // Lasting visual (has duration clip): emitted at apply and stopped on first update so it does not leak.
        let lasting_files = Files(lasting());
        let (mut w, c) = standing(Stands::Near, "");
        hand(&mut w, Some(&lasting_files), c, naming(kind, INSTANT, ROW));
        assert_eq!(told(&w), Told::Keep(ROW), "{name}: lasting shown at apply");
        w.visuals_mut().forget_shown();

        update(&mut w, Some(&lasting_files), c);
        assert_eq!(after(&w, c), Dropped, "{name}: instant effect drops at first update");
        assert_eq!(
            w.visuals().stops(),
            [(c, ID, false)],
            "{name}: non-impact-only visual is stopped at first update"
        );
    }
}

/// If an effect of a scripted type or a paralysis cannot show the row it names, then the effects manager shall
/// immediately write its engine integer 2 as 0. [StartEffectVisual 0x0079FC10: 0x0079FC4B, 0x0079FC55, 0x0079FC67,
/// 0x0079FCD5; the rows: no row above 0, refused by its APPLY_EFFECT, instant on a holder drawn above level 2]
#[test]
fn an_effect_that_cannot_show_its_row_has_it_cleared() {
    struct Case {
        name: &'static str,
        kind: i32,
        duration_type: i32,
        ints: &'static [i32],
        how: Stands,
        script: &'static str,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "it names row 0", kind: SCRIPTED_TYPE, duration_type: PERMANENT, ints: &[0, 0, 0], how: Stands::Near, script: "" },
        Case { name: "it has no engine arguments", kind: SCRIPTED_TYPE, duration_type: PERMANENT, ints: &[], how: Stands::Near, script: "" },
        Case { name: "a row below 0", kind: SCRIPTED_TYPE, duration_type: PERMANENT, ints: &[0, 0, -3], how: Stands::Near, script: "" },
        Case { name: "its holder's script refuses it", kind: SCRIPTED_TYPE, duration_type: TEMPORARY, ints: &[0, 0, ROW], how: Stands::Near, script: "rejecter" },
        Case { name: "an instant scripted effect far off", kind: SCRIPTED_TYPE, duration_type: INSTANT, ints: &[0, 0, ROW], how: Stands::Far, script: "" },
        Case { name: "an instant paralysis far off", kind: TYPE_PARALYZE, duration_type: INSTANT, ints: &[0, 0, ROW], how: Stands::Far, script: "" },
    ];
    for Case {
        name,
        kind,
        duration_type,
        ints,
        how,
        script,
    } in cases
    {
        let (mut w, c) = standing(how, script);
        let mut e = naming(kind, duration_type, ROW);
        e.engine.set_ints(ints.to_vec());
        hand(&mut w, None, c, e);
        let e = added(&w, c);
        assert_eq!(e.engine.ints().get(2), Some(&0), "{name}: the row written 0");
        assert!(!e.visual.is_made(), "{name}");
        assert_eq!(told(&w), Told::Nothing, "{name}");
        assert!(held_pictures(&w, c).is_empty(), "{name}");
    }
}

/// When an effect of type 6, 9, 10 or 11 naming a row is added, the effects manager shall never tell the host of its
/// visual. [ApplyEffect 0x007A0E30: the handlers 0x0079F300, 0x007A0610, 0x007A06F0 make none]
#[test]
fn a_shake_movement_rate_or_fade_shows_no_visual() {
    let cases = [
        ("a camera shake", TYPE_CAMERA_SHAKE),
        ("a movement rate", TYPE_MOVEMENT_RATE),
        ("a fade", TYPE_ALPHA),
        ("a movement rate's debuff", TYPE_MOVEMENT_RATE_DEBUFF),
    ];
    for (name, kind) in cases {
        let (mut w, c) = standing(Stands::Near, "");
        hand(&mut w, None, c, naming(kind, TEMPORARY, ROW));
        assert_eq!(told(&w), Told::Nothing, "{name}");
        assert!(held_pictures(&w, c).is_empty(), "{name}");
    }
}

/// When the host makes an effect's visual, the effect shall give it the scale of its engine float 3, or 1.0 where that
/// is below 1e-6. [GetVisualParams 0x0079F540: 0x0079F582, 0x0079F592]
#[test]
fn a_visuals_scale_is_the_effects_engine_float_3() {
    /// Fixture: a scale.
    const SCALE: f32 = 2.5;
    struct Case {
        name: &'static str,
        floats: &'static [f32],
        scale: f32,
    }
    #[rustfmt::skip]
    let cases: [Case; 4] = [
        Case { name: "its float 3", floats: &[0.0, 0.0, 0.0, SCALE], scale: SCALE },
        Case { name: "0 is below the bar", floats: &[0.0, 0.0, 0.0, 0.0], scale: 1.0 },
        Case { name: "a negative scale is below the bar", floats: &[0.0, 0.0, 0.0, -2.0], scale: 1.0 },
        Case { name: "no floats read 0", floats: &[], scale: 1.0 },
    ];
    for Case { name, floats, scale } in cases {
        let (mut w, c) = standing(Stands::Near, "");
        let mut e = naming(SCRIPTED_TYPE, TEMPORARY, ROW);
        e.engine.set_floats(floats.to_vec());
        hand(&mut w, None, c, e);
        assert_eq!(added(&w, c).visual_scale(), scale, "{name}");
    }
}

/// When the host makes an effect's visual, the effect shall give it the tint of its engine vector 3 with w 1.0 where
/// its engine integer 4 is not 0, and none otherwise. [GetVisualParams 0x0079F540: 0x0079F55B, 0x004D4E90]
#[test]
fn a_visuals_tint_is_the_effects_engine_vector_3() {
    /// Fixture: a tint.
    const TINT: Vec3 = Vec3::new(0.25, 0.5, 0.75);
    struct Case {
        name: &'static str,
        int_4: Option<i32>,
        tint: Option<[f32; 4]>,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { name: "integer 4 set", int_4: Some(1), tint: Some([TINT.x, TINT.y, TINT.z, 1.0]) },
        Case { name: "integer 4 of 0", int_4: Some(0), tint: None },
        Case { name: "no integer 4", int_4: None, tint: None },
    ];
    for Case { name, int_4, tint } in cases {
        let (mut w, c) = standing(Stands::Near, "");
        let mut e = naming(SCRIPTED_TYPE, TEMPORARY, ROW);
        if let Some(int_4) = int_4 {
            e.engine.set_ints([e.engine.ints(), &[0, int_4]].concat());
        }
        e.engine.set_vectors(vec![Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, TINT]);
        hand(&mut w, None, c, e);
        assert_eq!(told(&w), Told::Keep(ROW), "{name}");
        assert_eq!(added(&w, c).visual_tint(), tint, "{name}");
    }
}

/// When the host places a holder's graphics, the effects holder shall answer the id and row of each valid, lasting,
/// begun effect whose visual is made, in list order. [SEffectsHolder_CreateVisual 0x00697830; StartEffectVisual
/// 0x0079FC10]
#[test]
fn the_pictures_of_a_placed_holder_are_its_shown_visuals() {
    /// Fixture: scripted types (damage over time's, a cone's casting) and the area of effect's type.
    const TYPE_DOT: i32 = 1017;
    const TYPE_CONE_CASTING: i32 = 1030;
    const TYPE_AOE: i32 = 5;
    // (case, type, duration type, engine row, visual made, invalid, held mode, it shows)
    type Case = (&'static str, i32, i32, i32, bool, bool, i32, bool);
    let cases: [Case; 13] = [
        ("a lasting visual effect", VFX, PERMANENT, ROW, true, false, 0, true),
        (
            "a damage over time's fire crust",
            TYPE_DOT,
            TEMPORARY,
            10,
            true,
            false,
            0,
            true,
        ),
        (
            "a cone's casting",
            TYPE_CONE_CASTING,
            TEMPORARY,
            90139,
            true,
            false,
            0,
            true,
        ),
        ("a death's row", TYPE_DEATH, DURATION_DEATH, 10, true, false, 0, true),
        (
            "a paralysis's row",
            TYPE_PARALYZE,
            TEMPORARY,
            90162,
            true,
            false,
            0,
            true,
        ),
        ("an area of effect's row", TYPE_AOE, PERMANENT, 10, true, false, 0, true),
        ("held mode 2 is not held", VFX, PERMANENT, ROW, true, false, 2, true),
        ("a stopped visual", VFX, PERMANENT, ROW, false, false, 0, false),
        ("an ended effect's", VFX, PERMANENT, ROW, true, true, 0, false),
        (
            "an instant effect's, played once",
            VFX,
            INSTANT,
            ROW,
            true,
            false,
            0,
            false,
        ),
        ("a held visual", VFX, PERMANENT, ROW, true, false, 1, false),
        ("row 0", TYPE_DOT, TEMPORARY, 0, true, false, 0, false),
        (
            "a movement rate's row, no visual made",
            TYPE_MOVEMENT_RATE,
            TEMPORARY,
            90163,
            false,
            false,
            0,
            false,
        ),
    ];
    let (mut w, c) = holder("");
    let effects: Vec<EffectData> = (1..)
        .zip(cases)
        .map(
            |(id, (_, kind, duration_type, row, made, invalid, mode, _))| EffectData {
                id,
                kind,
                duration_type,
                invalid,
                visual: if made { Visual::Made } else { Visual::None },
                script: DataArrays::from(Lists {
                    ints: vec![row],
                    ..Lists::default()
                }),
                engine: DataArrays::from(Lists {
                    ints: vec![0, 0, row, 0, 0, mode],
                    ..Lists::default()
                }),
                ..EffectData::default()
            },
        )
        .collect();
    *w.effects_mut(c).unwrap() = effects.into();
    let pictures = held_pictures(&w, c);
    for (id, (name, _, _, row, _, _, _, shows)) in (1..).zip(cases) {
        assert_eq!(pictures.contains(&(id, i64::from(row))), shows, "{name}");
    }
    let ids: Vec<i32> = pictures.iter().map(|p| p.0).collect();
    assert!(ids.is_sorted(), "in list order: {ids:?}");
}

/// Who asks whether it draws its effects' pictures.
#[derive(Clone, Copy)]
enum Asker {
    /// A creature in an area.
    InArea,
    /// A creature in no area.
    NoArea,
    /// A creature whose area id names a creature.
    AreaIsACreature,
    /// An item a creature in an area holds, the item's own area id none.
    Wielded,
    /// An item whose holder is in no area, the item's own area id an area.
    HolderInNoArea,
    /// An item in the party's pool, which is no game object.
    InThePool,
    /// An item nobody holds.
    NobodyHolds,
}

fn asking(who: Asker) -> (World, u32) {
    let (mut w, c) = holder("");
    let area = area_of(&w, c);
    let item = |w: &mut World, owner: u32| {
        let item = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        });
        data.owner = owner;
        w.insert_part(item, data);
        item
    };
    let asker = match who {
        Asker::InArea => c,
        Asker::NoArea => {
            w.put_in_area(c, OBJECT_INVALID);
            c
        }
        Asker::AreaIsACreature => {
            let other = w.add(ObjectType::Creature, "d", "d", OBJECT_INVALID, Vec3::ZERO);
            w.put_in_area(c, other);
            c
        }
        Asker::Wielded => item(&mut w, c),
        Asker::HolderInNoArea => {
            let i = item(&mut w, c);
            w.put_in_area(i, area);
            w.put_in_area(c, OBJECT_INVALID);
            i
        }
        Asker::InThePool => {
            let party = w.party();
            item(&mut w, party)
        }
        Asker::NobodyHolds => item(&mut w, OBJECT_INVALID),
    };
    (w, asker)
}

/// When the host asks whether an object draws its effects' pictures, the effects holder shall answer yes only for one
/// in an area whose graphics are placed, an item's area being its holder's. [SEffectsHolder_CreateVisual 0x00697830:
/// 0x0069786C, 0x00697879; CCItem::GetArea 0x00753030: 0x0075303B, 0x0075304E]
#[test]
fn an_object_draws_its_pictures_in_an_area_with_its_graphics_placed() {
    struct Case {
        name: &'static str,
        who: Asker,
        placed: bool,
        draws: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 9] = [
        Case { name: "a creature in an area", who: Asker::InArea, placed: true, draws: true },
        Case { name: "its graphics not placed", who: Asker::InArea, placed: false, draws: false },
        Case { name: "a creature in no area", who: Asker::NoArea, placed: true, draws: false },
        Case { name: "a creature whose area id names a creature", who: Asker::AreaIsACreature, placed: true, draws: false },
        Case { name: "a wielded item where its wielder is", who: Asker::Wielded, placed: true, draws: true },
        Case { name: "a wielded item's graphics not placed", who: Asker::Wielded, placed: false, draws: false },
        Case { name: "an item whose holder is in no area, whatever its own", who: Asker::HolderInNoArea, placed: true, draws: false },
        Case { name: "an item in the party's pool", who: Asker::InThePool, placed: true, draws: false },
        Case { name: "an item nobody holds", who: Asker::NobodyHolds, placed: true, draws: false },
    ];
    for Case {
        name,
        who,
        placed,
        draws,
    } in cases
    {
        let (w, o) = asking(who);
        assert_eq!(draws_its_visuals(&w, o, placed), draws, "{name}");
    }
}

/// When the host makes a holder's effect picture, the visual effects manager shall own it by the holder, so the
/// holder's removal ends it and its area's does not. [SEffectsHolder_CreateVisual 0x00697830: 0x0069788B; 0x0079EC20]
#[test]
fn a_holders_effect_picture_is_owned_by_the_holder() {
    use crate::rendering::visual_effect::ending::EffectObjects;
    let (w, c) = asking(Asker::InArea);
    let area = area_of(&w, c);
    let picture = EffectObjects::create(c, false, Some(c));
    assert_eq!(picture.owner, Some(c));
    assert!(picture.is_of(c) && !picture.is_of(area));
}

/// When a load fills a holder's list, the effects holder shall make the visual of each valid lasting effect naming a
/// row, but a marker's and an innate visual effect's under a death, and tell the host nothing. [ReadFromSave
/// 0x00A64B10; ApplyAllEffects 0x007A17D0; ApplyVisualEffect 0x007A00A0: 0x007A00D6]
#[test]
fn a_loaded_holder_makes_the_visuals_its_effects_name() {
    struct Case {
        name: &'static str,
        how: Stands,
        e: EffectData,
        row: Option<i32>,
    }

    let saved = |kind: i32, duration_type: i32| {
        let mut e = naming(kind, duration_type, ROW);
        e.engine.set_ints(vec![0, 0, ROW]);
        e
    };
    #[rustfmt::skip]
    let cases: [Case; 7] = [
        Case { name: "a visual effect shows its row", how: Stands::Near, e: saved(VFX, PERMANENT), row: Some(ROW) },
        Case { name: "a scripted effect naming a row", how: Stands::Near, e: saved(SCRIPTED_TYPE, TEMPORARY), row: Some(ROW) },
        Case { name: "a scripted effect naming none", how: Stands::Near, e: naming(SCRIPTED_TYPE, TEMPORARY, 0), row: None },
        Case { name: "an innate visual effect of a dead holder", how: Stands::Dead, e: saved(VFX, INNATE), row: None },
        Case { name: "an instant effect's was played before the save", how: Stands::Near, e: saved(VFX, INSTANT), row: None },
        Case { name: "a marker's is left to its holder's first update", how: Stands::Near, e: saved(MARKER, INNATE), row: None },
        Case { name: "a visual effect never applied (an item's not worn)", how: Stands::Near, e: naming(VFX, PERMANENT, ROW), row: None },
    ];
    for Case { name, how, e, row } in cases {
        let (mut w, c) = standing(how, "");
        let saved = e.clone();
        let listed = w.effects_mut(c).unwrap();
        listed.with_invalid_mut().push(e);
        make_loaded(listed);
        let pictures: Vec<(i32, i64)> = row.map(|row| (ID, i64::from(row))).into_iter().collect();
        assert_eq!(held_pictures(&w, c), pictures, "{name}");
        let loaded = EffectData {
            visual: Visual::None,
            ..added(&w, c)
        };
        assert_eq!(loaded, saved, "{name}: nothing of the effect but its visual changes");
        assert!(
            w.visuals().orders().next().is_none(),
            "{name}: the host is told nothing by a load"
        );
    }
}

/// The game's files, answering the clips of the visual of [`ROW`] and of no other row.
struct Files(VisualClips);

impl crate::world::game::Data for Files {
    fn visual_clip_seconds(&self, row: i32) -> Option<VisualClips> {
        (row == ROW).then_some(self.0)
    }
}

/// Fixture: a visual's clips: an impact of 1 s, a duration clip of 4 s, a fade of 2 s.
fn lasting() -> VisualClips {
    let mut clips = VisualClips::default();
    clips.set(Phase::Impact, 1.0);
    clips.set(Phase::Duration, 4.0);
    clips.set(Phase::Cessation, 2.0);
    clips
}

/// Fixture: a visual that is an impact of 1 s alone.
fn impact_alone() -> VisualClips {
    let mut clips = VisualClips::default();
    clips.set(Phase::Impact, 1.0);
    clips
}

/// [`DURATION_MS`] ended by the fade's 2 s early, once and twice.
const FADED_MS: i32 = 8_000;
const FADED_TWICE_MS: i32 = 6_000;
/// An instant effect made temporary for the impact's 1 s and the duration clip's 4 s, and for the impact alone.
const IMPACT_AND_DURATION_MS: i32 = 5_000;
const IMPACT_MS: i32 = 1_000;

/// What a visual's tree is in the files.
#[derive(Clone, Copy)]
enum Tree {
    Lasting,
    Impact,
    NoFiles,
}

/// What became of an added effect at its holder's first update.
#[derive(Debug, PartialEq)]
enum After {
    /// Listed with this duration type and duration.
    Lasts(i32, i32),
    /// Gone from the list.
    Dropped,
}

fn after(w: &World, c: u32) -> After {
    find(w, c, ID).map_or(Dropped, |e| Lasts(e.duration_type, e.duration_ms))
}

/// Engine flags for the fit's table: none, flag 5 of 1, 0, 2 and -1, and flags ending before 5.
const NO_FLAGS: &[i32] = &[];
const FLAG_5_IS_1: &[i32] = &[0, 0, 0, 0, 0, 1];
const FLAG_5_IS_0: &[i32] = &[0, 0, 0, 0, 0, 0];
const FLAG_5_IS_2: &[i32] = &[0, 0, 0, 0, 0, 2];
const FLAG_5_IS_MINUS_1: &[i32] = &[0, 0, 0, 0, 0, -1];
const FLAGS_BEFORE_5: &[i32] = &[1, 1, 1, 1, 1];

/// At its holder's first update after its visual is made, the effects manager shall fit a visual effect's duration to
/// its visual's clips, and an effect of any other type keeps its own. [AgeEffect 0x007A0B10: 0x007A0B6C;
/// FitDurationToVisual 0x0079FA70; IsHeldOrNonVisualEffect 0x0079F380: 0x0079F392, 0x0079F398; GetFlag 0x00A5A280]
#[test]
fn a_visual_effects_first_update_fits_its_duration_to_its_visual() {
    struct Case {
        name: &'static str,
        kind: i32,
        duration_type: i32,
        flags: &'static [i32],
        tree: Tree,
        left: After,
    }
    #[rustfmt::skip]
    let cases: [Case; 13] = [
        Case { name: "a temporary one ends the fade early", kind: VFX, duration_type: TEMPORARY, flags: NO_FLAGS, tree: Lasting, left: Lasts(TEMPORARY, FADED_MS) },
        Case { name: "an instant lasting one", kind: VFX, duration_type: INSTANT, flags: NO_FLAGS, tree: Lasting, left: Lasts(TEMPORARY, IMPACT_AND_DURATION_MS) },
        Case { name: "an instant impact alone stays instant and goes", kind: VFX, duration_type: INSTANT, flags: NO_FLAGS, tree: Impact, left: Dropped },
        Case { name: "a lasting one, an impact alone", kind: VFX, duration_type: PERMANENT, flags: NO_FLAGS, tree: Impact, left: Lasts(TEMPORARY, IMPACT_MS) },
        Case { name: "a lasting one lasting keeps", kind: VFX, duration_type: PERMANENT, flags: NO_FLAGS, tree: Lasting, left: Lasts(PERMANENT, DURATION_MS) },
        Case { name: "flag 5 of 1 keeps", kind: VFX, duration_type: TEMPORARY, flags: FLAG_5_IS_1, tree: Lasting, left: Lasts(TEMPORARY, DURATION_MS) },
        Case { name: "flag 5 of 0 is fitted", kind: VFX, duration_type: TEMPORARY, flags: FLAG_5_IS_0, tree: Lasting, left: Lasts(TEMPORARY, FADED_MS) },
        Case { name: "flag 5 of 2 is fitted", kind: VFX, duration_type: TEMPORARY, flags: FLAG_5_IS_2, tree: Lasting, left: Lasts(TEMPORARY, FADED_MS) },
        Case { name: "flag 5 of -1 is fitted", kind: VFX, duration_type: TEMPORARY, flags: FLAG_5_IS_MINUS_1, tree: Lasting, left: Lasts(TEMPORARY, FADED_MS) },
        Case { name: "flags ending before 5 read 0", kind: VFX, duration_type: TEMPORARY, flags: FLAGS_BEFORE_5, tree: Lasting, left: Lasts(TEMPORARY, FADED_MS) },
        Case { name: "a scripted type keeps", kind: SCRIPTED_TYPE, duration_type: TEMPORARY, flags: NO_FLAGS, tree: Lasting, left: Lasts(TEMPORARY, DURATION_MS) },
        Case { name: "an instant scripted one is started and goes", kind: SCRIPTED_TYPE, duration_type: INSTANT, flags: NO_FLAGS, tree: Lasting, left: Dropped },
        Case { name: "without the files nothing is fitted", kind: VFX, duration_type: TEMPORARY, flags: NO_FLAGS, tree: NoFiles, left: Lasts(TEMPORARY, DURATION_MS) },
    ];
    for Case {
        name,
        kind,
        duration_type,
        flags,
        tree,
        left,
    } in cases
    {
        let files = match tree {
            Lasting => Some(Files(lasting())),
            Impact => Some(Files(impact_alone())),
            NoFiles => None,
        };
        let data = files.as_ref().map(|f| f as &dyn crate::world::game::Data);
        let (mut w, c) = standing(Stands::Near, "");
        let mut e = naming(kind, duration_type, ROW);
        e.engine.set_flags(flags.to_vec());
        hand(&mut w, None, c, e);
        update(&mut w, data, c);
        assert_eq!(after(&w, c), left, "{name}");
        update(&mut w, data, c);
        assert_eq!(after(&w, c), left, "{name}: fitted once");
    }
    // An instant lasting one, made temporary for its clips at its holder's first update after its apply, counts from
    // that update (the duration type read after the fit, 0x007A0B75, 0x007A0BFC): there for 5 s, gone after.
    let files = Files(lasting());
    let (mut w, c) = standing(Stands::Near, "");
    update(&mut w, Some(&files), c);
    hand(&mut w, None, c, naming(VFX, INSTANT, ROW));
    let elapsed = |w: &World| find(w, c, ID).map(|e| (e.started, e.elapsed_ms));
    w.clock_mut().now += 0.5;
    update(&mut w, Some(&files), c);
    assert_eq!(
        elapsed(&w),
        Some((true, 500)),
        "fitted and started, given that update's step"
    );
    w.clock_mut().now += 4.0;
    update(&mut w, Some(&files), c);
    assert_eq!(elapsed(&w), Some((true, 4500)), "still held at 4.5 s");
    w.clock_mut().now += 1.0;
    update(&mut w, Some(&files), c);
    assert_eq!(elapsed(&w), None, "ended once its visual's clips are over");
}

/// When a holder's effects are applied again, the effects manager shall take off the holder's list an instant visual
/// effect whose visual is not made while the holder is drawn above model level 2, and keep a lasting one, its visual
/// made again. [ApplyVisualEffect 0x007A00A0: the answer 1 at 0x007A00E4; ShouldStartEffectVisual 0x007C4A60;
/// ApplyAllEffects 0x007A1650; ForEachMatchingEffect 0x0079F5D0: the drop on 1]
#[test]
fn an_instant_visual_applied_again_on_a_holder_drawn_far_off_is_dropped() {
    const LASTING_ID: i32 = ID + 1;
    let (mut w, c) = standing(Stands::Near, "");
    hand(&mut w, None, c, naming(VFX, INSTANT, ROW));
    hand(
        &mut w,
        None,
        c,
        EffectData {
            id: LASTING_ID,
            ..naming(VFX, PERMANENT, ROW)
        },
    );
    stop_all_effect_visuals(&mut w, c);
    w.insert_model_level(c, INSTANT_VISUAL_LAST_LEVEL + 1);
    applied_again(&mut w, c);
    let listed: Vec<(i32, bool)> = w
        .effects(c)
        .unwrap()
        .list
        .iter()
        .map(|e| (e.id, e.visual.is_made()))
        .collect();
    assert_eq!(listed, [(LASTING_ID, true)]);
}

/// When a visual effect's visual is made again, by its effects applied again or by a load, the effects manager shall
/// fit its duration again at its holder's next update. [ApplyVisualEffect 0x007A00A0: 0x007A0104; AgeEffect
/// 0x007A0B10: 0x007A0B6C; WriteToSave 0x00A65490]
#[test]
fn a_visual_made_again_is_fitted_again_at_the_next_update() {
    let files = Files(lasting());
    let (mut w, c) = standing(Stands::Near, "");
    hand(&mut w, None, c, naming(VFX, TEMPORARY, ROW));
    update(&mut w, Some(&files), c);
    assert_eq!(added(&w, c).duration_ms, FADED_MS);
    stop_all_effect_visuals(&mut w, c);
    applied_again(&mut w, c);
    update(&mut w, Some(&files), c);
    assert_eq!(
        added(&w, c).duration_ms,
        FADED_TWICE_MS,
        "made again by its effects applied again"
    );

    // A loaded one: a save keeps neither the started byte nor the visual.
    let (mut w, c) = standing(Stands::Near, "");
    let mut e = naming(VFX, TEMPORARY, ROW);
    e.engine.set_ints(vec![0, 0, ROW]);
    let listed = w.effects_mut(c).unwrap();
    listed.with_invalid_mut().push(e);
    make_loaded(listed);
    update(&mut w, Some(&files), c);
    assert_eq!(added(&w, c).duration_ms, FADED_MS, "a load's");

    // A visual stopped before the first update is not made again by it: nothing is fitted.
    let (mut w, c) = standing(Stands::Near, "");
    hand(&mut w, None, c, naming(VFX, TEMPORARY, ROW));
    stop_all_effect_visuals(&mut w, c);
    update(&mut w, Some(&files), c);
    assert_eq!(added(&w, c).duration_ms, DURATION_MS, "stopped before its first update");
}

/// When a valid effect whose visual is made is removed, the effects manager shall immediately tell the host to stop
/// that visual with its fade, once. [RemoveEffect 0x007A08E0; RaiseRemoveEffect 0x007A0840: 0x007A08C0;
/// RemoveVisualEffect 0x007A0150: 0x007A0162, 0x007A017E]
#[test]
fn a_removed_effects_visual_is_stopped_at_the_removal() {
    // A scripted type's, removed by a script by its type.
    let (mut w, c) = holder("keeper");
    let e = made(&mut w, Some(&SHOWN), c, SCRIPTED);
    let e = set(&mut w, c, SET_EFFECT_ENGINE_INTEGER, e, 2, Value::Int(VISUAL));
    apply(&mut w, Some(&SHOWN), c, c, e, DURATION_PERMANENT, 0.0);
    let id = list_of(&w, c).with_invalid()[0].id;
    remove_kind(&mut w, c, SCRIPTED);
    assert_eq!(w.visuals().stops(), [(c, id, false)], "a scripted type's");
    assert!(held_pictures(&w, c).is_empty(), "a scripted type's");
    remove_kind(&mut w, c, SCRIPTED);
    assert_eq!(
        w.visuals().stops(),
        [(c, id, false)],
        "an ended effect is not ended again"
    );

    // A visual effect's, removed by a script by any type.
    let (mut w, c) = holder("");
    apply_visual(&mut w, c, VISUAL, DURATION_PERMANENT);
    let id = list_of(&w, c).with_invalid()[0].id;
    remove_kind(&mut w, c, 0);
    assert_eq!(w.visuals().stops(), [(c, id, false)], "a visual effect's");
    assert!(held_pictures(&w, c).is_empty(), "a visual effect's");

    // An effect by its id, as the engine removes it.
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    hold_started_visual(&mut w, c, SCRIPTED_TYPE, ID);
    let log = removed(&mut w, c, ID);
    assert_eq!(log.first().map(String::as_str), Some(REMOVE_EFFECT_EVENT), "by its id");
    assert_eq!(w.visuals().stops(), [(c, ID, false)], "by its id");
    assert!(effect_on(&w, c).is_empty(), "by its id: ended");
}

/// When a valid effect whose visual is not made is removed, the effects manager shall run its REMOVE_EFFECT and tell
/// the host to stop nothing. [RaiseRemoveEffect 0x007A0840; RemoveVisualEffect 0x007A0150: 0x007A0162]
#[test]
fn a_removed_effect_without_a_visual_stops_nothing() {
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let mut e = held(SCRIPTED_TYPE, DURATION_PERMANENT, 0, c, ID);
    e.engine.set_ints(vec![0, 0, 0]);
    w.effects_mut(c).unwrap().push(e);
    let log = removed(&mut w, c, ID);
    assert_eq!(log.first().map(String::as_str), Some(REMOVE_EFFECT_EVENT));
    assert!(w.visuals().stops().is_empty());
}

/// At each of its holder's updates, the effects manager shall hide a marker's visual while the LootShimmer option is
/// off or a conversation runs, and make it again otherwise, the marker kept listed and valid. [AgeEffect 0x007A0B10:
/// 0x007A0BD4 to 0x007A0BDD, 0x007A0BE6, 0x007A0BF1]
#[test]
fn a_markers_visual_follows_the_option_and_the_game_mode_at_each_update() {
    use crate::gui::GameMode;
    let marker = |w: &World, c: u32| held_pictures(w, c).len();
    let (mut w, c) = holder("");
    w.interface_mut().loot_shimmer = true;
    w.enter_mode(GameMode::Explore);
    apply_kind(&mut w, None, c, MARKER, DURATION_PERMANENT, 0.0);
    assert_eq!(marker(&w, c), 1, "made at the apply with the option on");
    w.interface_mut().loot_shimmer = false;
    update(&mut w, None, c);
    assert_eq!(marker(&w, c), 0, "the option off");
    assert_eq!(listed(&w, c), [(MARKER, false)]);
    w.interface_mut().loot_shimmer = true;
    update(&mut w, None, c);
    assert_eq!(marker(&w, c), 1, "the option on again");
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
    update(&mut w, None, c);
    assert_eq!(marker(&w, c), 0, "a conversation");
    assert_eq!(listed(&w, c), [(MARKER, false)]);

    // The step is the marker's alone: an innate visual a death stopped stays stopped through it.
    let (mut w, c) = holder("");
    w.interface_mut().loot_shimmer = true;
    w.enter_mode(GameMode::Explore);
    write_health(&mut w, c, 20.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    write_health(&mut w, c, 0.0);
    update(&mut w, None, c);
    assert!(held_pictures(&w, c).is_empty(), "an innate visual under a death");
}

/// When a conversation starts, the world shall immediately tell the host to stop with its fade the made visual of each
/// valid marker on a lootable object of its area. [ClearType2EffectVisualsInArea 0x007F2FF0; StopEffectVisualsMatching
/// 0x007A07F0]
#[test]
fn a_conversations_start_hides_the_markers_of_its_area() {
    struct Case {
        name: &'static str,
        effects: Vec<EffectData>,
        unmade: Vec<bool>,
        stopped: Vec<i32>,
    }

    let effect = |id: i32, kind: i32, made: bool, valid: bool| {
        let mut e = EffectData {
            id,
            kind,
            duration_type: if kind == MARKER { TEMPORARY } else { INNATE },
            invalid: !valid,
            ..EffectData::default()
        };
        if made {
            e.engine.set_ints(vec![0, 0, ROW]);
            e.visual = Visual::Made;
        }
        e
    };
    let cases: [Case; 2] = [
        Case {
            name: "a marker's made visual; an unmade marker and a visual effect are left",
            effects: vec![
                effect(1, MARKER, true, true),
                effect(2, VFX, true, true),
                effect(3, MARKER, false, true),
            ],
            unmade: vec![true, false, true],
            stopped: vec![1],
        },
        Case {
            name: "an ended marker keeps its visual",
            effects: vec![effect(1, MARKER, true, false)],
            unmade: vec![false],
            stopped: vec![],
        },
    ];
    for Case {
        name,
        effects,
        unmade,
        stopped,
    } in cases
    {
        let (mut w, area) = world();
        let corpse = creature(&mut w, area, 0, Vec3::ZERO);
        w.set_dead_for_test(corpse, true);
        w.set_money(corpse, 5);
        *w.effects_mut(corpse).unwrap() = effects.into();
        w.clear_type2_effect_visuals_in_area(area, &crate::game::NO_TABLES);
        let effects = list_of(&w, corpse).with_invalid();
        let now: Vec<bool> = effects.iter().map(|e| !e.visual.is_made()).collect();
        assert_eq!(now, unmade, "{name}");
        let stops: Vec<(u32, i32, bool)> = stopped.into_iter().map(|id| (corpse, id, false)).collect();
        assert_eq!(w.visuals().stops(), stops, "{name}");
    }
}

/// A candidate of the covering visual's table: shown (valid, its visual made), invalid, or with no visual made.
#[derive(Clone, Copy)]
enum Mark {
    Shown,
    Invalid,
    Unmade,
}

/// The effect the host asks about: none, one whose visual is going (passed over by its id, the bar 0), or one whose
/// visual has just been made (its own Priority the bar).
#[derive(Clone, Copy)]
enum Asked {
    Nothing,
    Going(i32),
    Coming(i32),
}

/// When the host asks for a holder's covering visual, the effects manager shall answer the valid effect with a made
/// visual whose row has the highest vfx_base Priority above the bar, the first of equals. [SelectTopEffectVisual
/// 0x0079F7A0: 0x0079F7E8, 0x0079F80B, 0x0079F82F, 0x0079F86C, 0x0079F8A8, 0x0079F8BD, 0x0079F8D2; 0x0079ECB4]
#[test]
fn the_covering_visual_is_the_highest_priority_made_one() {
    /// Fixture: the row every candidate names in its script integer 0, of the highest Priority where a table has it: it
    /// is never what is ranked.
    const SCRIPT_ROW: i32 = 99;
    /// Fixture: Priorities by row, row 5's above row 4's; and the script row's above the engine rows 5 and 6.
    const FIVE_OVER_FOUR: &[(i32, i32)] = &[(5, 500), (4, 400)];
    const SCRIPT_ROW_HIGHEST: &[(i32, i32)] = &[(5, 10), (6, 20), (SCRIPT_ROW, 900)];
    struct Case {
        name: &'static str,
        candidates: &'static [(i32, i32, Mark)],
        priorities: &'static [(i32, i32)],
        asked: Asked,
        answer: Option<i32>,
    }
    #[rustfmt::skip]
    let cases: [Case; 16] = [
        Case { name: "an effect naming row 0 is none", candidates: &[(1, 0, Shown), (2, 5, Shown)], priorities: &[(0, 900), (5, 10)], asked: Nothing, answer: Some(2) },
        Case { name: "an invalid effect is none", candidates: &[(1, 9, Invalid), (2, 5, Shown)], priorities: &[(9, 900), (5, 10)], asked: Nothing, answer: Some(2) },
        Case { name: "the one going is passed over", candidates: &[(1, 9, Shown), (2, 5, Shown)], priorities: &[(9, 900), (5, 10)], asked: Going(1), answer: Some(2) },
        Case { name: "with none going the highest", candidates: &[(1, 9, Shown), (2, 5, Shown)], priorities: &[(9, 900), (5, 10)], asked: Nothing, answer: Some(1) },
        Case { name: "coming outranks equals", candidates: &[(1, 5, Shown), (2, 5, Shown), (3, 4, Shown)], priorities: FIVE_OVER_FOUR, asked: Coming(1), answer: None },
        Case { name: "one above the coming wins", candidates: &[(1, 5, Shown), (4, 6, Shown)], priorities: &[(5, 500), (6, 600)], asked: Coming(1), answer: Some(4) },
        Case { name: "the same going chooses from 0", candidates: &[(1, 5, Shown), (4, 6, Shown)], priorities: &[(5, 500), (6, 600)], asked: Going(1), answer: Some(4) },
        Case { name: "a Priority of 0 or below never", candidates: &[(1, 5, Shown), (2, 6, Shown)], priorities: &[(5, 0), (6, -3)], asked: Nothing, answer: None },
        Case { name: "nor with one going", candidates: &[(1, 5, Shown), (2, 6, Shown)], priorities: &[(5, 0), (6, -3)], asked: Going(1), answer: None },
        Case { name: "the engine row's Priority", candidates: &[(1, 5, Shown), (2, 6, Shown)], priorities: SCRIPT_ROW_HIGHEST, asked: Nothing, answer: Some(2) },
        Case { name: "a row the table lacks is 0", candidates: &[(1, 77, Shown)], priorities: &[(5, 10)], asked: Nothing, answer: None },
        Case { name: "the first of equals", candidates: &[(3, 4, Shown), (2, 5, Shown), (1, 5, Shown)], priorities: FIVE_OVER_FOUR, asked: Nothing, answer: Some(2) },
        Case { name: "a top with no visual lays nothing", candidates: &[(1, 9, Unmade), (2, 5, Shown)], priorities: &[(9, 900), (5, 500)], asked: Nothing, answer: None },
        Case { name: "no effect, nothing", candidates: &[], priorities: &[(5, 500)], asked: Nothing, answer: None },
        Case { name: "the only one going leaves nothing", candidates: &[(1, 5, Shown)], priorities: &[(5, 500)], asked: Going(1), answer: None },
        Case { name: "the only one coming outranks nothing", candidates: &[(1, 5, Shown)], priorities: &[(5, 500)], asked: Coming(1), answer: None },
    ];
    for Case {
        name,
        candidates,
        priorities,
        asked,
        answer,
    } in cases
    {
        let effects = candidates
            .iter()
            .map(|&(id, row, mark)| {
                let mut e = top_candidate(id, row);
                e.script.set_ints(vec![SCRIPT_ROW]);
                e.invalid = matches!(mark, Invalid);
                if matches!(mark, Unmade) {
                    e.visual = Visual::None;
                }
                e
            })
            .collect();
        let mut w = World::default();
        let c = listing(&mut w, effects);
        let data = priority_rows(priorities);
        let (effect, applying) = match asked {
            Nothing => (None, false),
            Going(id) => (Some(listed_effect(&w, c, id)), false),
            Coming(id) => (Some(listed_effect(&w, c, id)), true),
        };
        assert_eq!(
            covering_visual(&data, &w, c, effect.as_ref(), applying),
            answer,
            "{name}"
        );
    }
    // A holder that is no object has none.
    let w = World::default();
    assert_eq!(
        covering_visual(&priority_rows(&[(5, 10)]), &w, 9_999, None, false),
        None,
        "no holder"
    );

    // A visual stopped: the choice that passes over it takes the next; one that does not is blocked by it.
    let mut w = World::default();
    let data = priority_rows(&[(ROW, 900), (5, 500)]);
    let c = drawn(&mut w, "");
    hold_visual(&mut w, c, 1);
    w.effects_mut(c).unwrap().push(top_candidate(2, 5));
    assert_eq!(covering_visual(&data, &w, c, None, false), Some(1), "before the stop");
    stop(&mut w, c, 1);
    let going = listed_effect(&w, c, 1);
    assert_eq!(
        covering_visual(&data, &w, c, Some(&going), false),
        Some(2),
        "the stop's own choice"
    );
    assert_eq!(covering_visual(&data, &w, c, None, false), None, "a later choice");
}

/// When a script runs ApplyEffectVisualEffect on an object that is no area, the effect commands shall immediately list
/// on it a type-4 effect of the row and ability, its duration type the low byte given.
/// [`ScriptCommand::EFFECTVISUALEFFECT` 0x0065D300: no `Prepare`, no death test, the row in script int 0 and engine int
/// 2; `AddEffect` 0x007A1A20]
#[test]
fn apply_effect_visual_effect_lists_a_visual_effect_on_any_object() {
    /// Fixture: a duration type whose low byte is 2 (temporary), as a script may pass it.
    const TEMPORARY_HIGH: i32 = 0x100 + DURATION_TEMPORARY;
    /// Fixture: an ability, an impact's.
    const ABILITY: i32 = 200_254;
    struct Case {
        name: &'static str,
        target: ObjectType,
        /// A valid death effect listed on the target before the command.
        dead: bool,
        given: i32,
        /// The duration type listed; none for nothing listed.
        listed_as: Option<i32>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a waypoint, the low byte", target: ObjectType::Waypoint, dead: false, given: TEMPORARY_HIGH, listed_as: Some(DURATION_TEMPORARY) },
        Case { name: "a creature, innate", target: ObjectType::Creature, dead: false, given: DURATION_INNATE, listed_as: Some(DURATION_INNATE) },
        Case { name: "a creature under a death, innate all the same", target: ObjectType::Creature, dead: true, given: DURATION_INNATE, listed_as: Some(DURATION_INNATE) },
        Case { name: "a creature, instant", target: ObjectType::Creature, dead: false, given: DURATION_INSTANT, listed_as: Some(DURATION_INSTANT) },
        Case { name: "an area takes none", target: ObjectType::Area, dead: false, given: DURATION_PERMANENT, listed_as: None },
    ];
    for Case {
        name,
        target,
        dead,
        given,
        listed_as,
    } in cases
    {
        let (mut w, c) = holder("");
        let area = area_of(&w, c);
        let target = match target {
            ObjectType::Area => area,
            ObjectType::Creature => c,
            other => w.add(other, "o", "", area, Vec3::new(4.0, 5.0, 0.0)),
        };
        if dead {
            let death = EffectData {
                id: DEATH_ID,
                kind: TYPE_DEATH,
                duration_type: DURATION_DEATH,
                ..EffectData::default()
            };
            w.effects_mut(target).unwrap().push(death);
        }
        let args = [
            Value::Object(c),
            Value::Object(target),
            Value::Int(ROW),
            Value::Int(given),
            Value::Float(3.0),
            Value::Int(ABILITY),
        ];
        cmd(&mut w, None, c, APPLY_EFFECT_VISUAL_EFFECT, &args);
        let on: Vec<EffectData> = list_of(&w, target).valid().filter(|e| e.kind == VFX).cloned().collect();
        let Some(duration_type) = listed_as else {
            assert!(on.is_empty(), "{name}");
            continue;
        };
        assert_eq!(
            (on[0].kind, on[0].duration_type, on[0].ability),
            (VFX, duration_type, ABILITY),
            "{name}"
        );
        assert_eq!(on[0].script.ints(), [ROW], "{name}");
        if duration_type == DURATION_INSTANT {
            let played = w.visuals().played_once();
            assert_eq!(
                (played[0].1.script.ints(), played[0].1.ability),
                (&[ROW][..], ABILITY),
                "{name}"
            );
        } else if !dead {
            assert_eq!(
                (on[0].script.objects(), engine_row(&on[0])),
                (&[target][..], ROW),
                "{name}"
            );
        }
    }
}

// The set-up and rows these requirements alone use.

/// Fixture: vfx_base's Priority by row ID, read by its column hash (`CCVisualEffect::GetRowPriority` 0x007E9CA0).
fn priority_rows(rows: &[(i32, i32)]) -> crate::test_support::TableRows {
    use crate::rendering::emitter::{PRIORITY_HASH, VISUAL_EFFECTS};
    rows.iter()
        .fold(crate::test_support::TableRows::default(), |t, &(id, priority)| {
            t.int_hashed(VISUAL_EFFECTS, PRIORITY_HASH as i32, id, priority)
        })
}

/// A visual effect of this id whose visual is made from `row` (its engine int 2, the one `VfxIs` and the Priority
/// read).
fn top_candidate(id: i32, row: i32) -> EffectData {
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, OBJECT_INVALID, id);
    e.engine.set_ints(vec![0, 0, row]);
    e.visual = crate::game::effects::Visual::Made;
    e
}

/// A creature listing these effects, in this order.
fn listing(world: &mut World, effects: Vec<EffectData>) -> u32 {
    let c = drawn(world, "");
    *world.effects_mut(c).unwrap() = effects.into();
    c
}

/// The effect of `id` on the holder's list.
fn listed_effect(world: &World, holder: u32, id: i32) -> EffectData {
    list_of(world, holder).iter().find(|e| e.id == id).unwrap().clone()
}
