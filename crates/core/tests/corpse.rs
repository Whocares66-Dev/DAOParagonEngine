//! The corpse-decay contracts of a creature's update (`CCCreature::UpdateCorpseDecay` 0x006BC670, with
//! `SEffectsHolder::HasTopDeathEffect` 0x0079F4A0): when a corpse's clock runs, when it fades and when it is gone.

mod common;

use common::{creature, set_health, world};
use paragon_core::{DURATION_DEATH, EffectData, Functions, World, decay_corpse_hidden, decay_corpses_shown};

/// No tables: every appearance's DecayBehaviour is 0 (it decays).
struct NoTables;

impl paragon_core::Data for NoTables {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// A death effect (duration type 6), its flag 3 (DEATH raised, the effect's +0x54 flags) as given.
fn death_effect(raised: bool, invalid: bool) -> EffectData {
    EffectData {
        duration_type: DURATION_DEATH,
        marks: vec![0, 0, 0, i32::from(raised)],
        invalid,
        ..EffectData::default()
    }
}

/// A dead creature holding `effects`.
fn corpse(w: &mut World, area: u32, effects: Vec<EffectData>) -> u32 {
    let c = creature(w, area, 0, [0.0; 3]);
    set_health(w, c, 0.0);
    w.get_mut(c).unwrap().effects = effects;
    c
}

/// `n` frames of `seconds`, both halves of the decay's update and the destroys due.
fn run(w: &mut World, seconds: f32, n: usize) {
    for _ in 0..n {
        w.now += f64::from(seconds);
        let mut f = Functions::new(w);
        f.data = Some(&NoTables);
        decay_corpses_shown(&mut f, seconds);
        for id in f.world.update_order() {
            decay_corpse_hidden(&mut f, id, seconds);
        }
        w.destroy_due();
    }
}

/// `UpdateCorpseDecay` 0x006BC691 (`HasTopDeathEffect(+0x70, true)`, its flag test 0x0079F4C9-0x0079F4CB): a dead creature
/// whose death effect has not yet raised DEATH counts no decay time, however long it lies; once its DEATH is raised the
/// clock runs and the corpse goes.
#[test]
fn update_corpse_decay_waits_for_the_death_to_be_raised() {
    let (mut w, area) = world();
    let c = corpse(&mut w, area, vec![death_effect(false, false)]);
    run(&mut w, 1.0, 70);
    assert_eq!(w.get(c).unwrap().creature.decay.dead_ms, 0.0);
    w.get_mut(c).unwrap().effects[0].marks[3] = 1;
    run(&mut w, 1.0, 70);
    assert!(w.get(c).is_none(), "decayed once its DEATH was raised");
}

/// `HasTopDeathEffect` 0x0079F4C0: the top effect is chosen among every listed effect, invalid ones too
/// (`FindTopAnimationEffect` 0x00A64640 tests no validity; the latest of equal priority wins), and an invalid top answers
/// no (0x0079F4B4, 0x0079F4BA the death duration): a corpse whose latest death effect is invalid does not decay, though it
/// holds an earlier valid one.
#[test]
fn has_top_death_effect_answers_no_for_an_invalid_top() {
    let (mut w, area) = world();
    let c = corpse(&mut w, area, vec![death_effect(true, false), death_effect(true, true)]);
    run(&mut w, 1.0, 70);
    assert_eq!(w.get(c).unwrap().creature.decay.dead_ms, 0.0);
}

/// `UpdateCorpseDecay` 0x006BC67F: a living creature's update changes nothing, so one revived while it waited to fade keeps
/// its place on the pending list and counts toward CorpseLimit (0x006BC6D7): with a limit of 0 the next corpse is cut to
/// delay 0 (`SetDecayDelay`, 0x0069F360) and starts to fade at once.
#[test]
fn update_corpse_decay_leaves_a_revived_creature_on_the_pending_list() {
    let (mut w, area) = world();
    // A graphics detail outside 0 to 3 gives `GetCorpseLimit` (0x007C4BD0) its 0.
    w.interface.graphics_detail_level = 4;
    let revived = corpse(&mut w, area, vec![death_effect(true, false)]);
    run(&mut w, 1.0, 1);
    set_health(&mut w, revived, 5.0);
    run(&mut w, 1.0, 1);
    let next = corpse(&mut w, area, vec![death_effect(true, false)]);
    run(&mut w, 1.0, 1);
    let d = &w.get(next).unwrap().creature.decay;
    assert!(d.delay_set, "cut to delay 0 by the revived creature's entry");
    assert!(d.fade.is_some(), "fading at once");
}

/// `UpdateCorpseDecay` 0x006BC6F9: at the end the fade is `SetFade(0.0, false)`: alpha 0 (what `ApplyFade` 0x00695080 gives the
/// model as its opacity: the corpse is not drawn) with the flag +0x1A4 clear, and `DecayCorpse(true)` runs whatever the step did
/// before (its own once-only guard, +0x794); the corpse is gone as the step's destroy falls due.
#[test]
fn update_corpse_decay_ends_at_alpha_zero() {
    let (mut w, area) = world();
    let c = corpse(&mut w, area, vec![death_effect(true, false)]);
    run(&mut w, 1.0, 59);
    assert!(
        w.get(c).unwrap().creature.decay.fade.is_some(),
        "fading in its last 2 s"
    );
    run(&mut w, 0.5, 2);
    assert!(w.get(c).is_none_or(|o| o.creature.decay.fade == Some(0.0)));
    assert!(w.get(c).is_none_or(|_| paragon_core::corpse_fade(&w, c) == Some(0.0)));
    run(&mut w, 1.0, 1);
    assert!(w.get(c).is_none());
}

/// CCCreature::OnHealthChanged 0x006BC4B0 (the revive branch, 0x006BC586): it resets the clock and calls no `SetFade`
/// (0x00695060, the only writer of the alpha), so a creature revived during its fade keeps the alpha it had.
#[test]
fn cccreature_on_health_changed_revive_leaves_the_corpse_fade() {
    let (mut w, area) = world();
    let c = corpse(&mut w, area, vec![death_effect(true, false)]);
    run(&mut w, 1.0, 59);
    let faded = paragon_core::corpse_fade(&w, c).expect("fading in its last 2 s");
    assert!(faded > 0.0 && faded < 1.0, "{faded}");
    set_health(&mut w, c, 5.0);
    run(&mut w, 0.1, 1);
    assert_eq!(paragon_core::corpse_fade(&w, c), Some(faded), "no SetFade on a revive");
}

/// CCObject::SetVisible 0x0069A950 (SetVisibilityImmediate 0x00695C20 / UpdateFade 0x00695A90, each ending in SetFade 0x00695060):
/// a creature whose corpse ended (its stored fade 0) and is reused, hidden by `SetActive(0)` and shown by `SetActive(1)`, is
/// drawn whole again.
#[test]
fn cccreature_reused_after_its_corpse_ended_has_full_alpha() {
    let (mut w, area) = world();
    let c = corpse(&mut w, area, vec![death_effect(true, false)]);
    run(&mut w, 1.0, 59);
    assert!(paragon_core::corpse_fade(&w, c).is_some());
    paragon_core::set_visible(&mut w, c, false, 0.0, 0.0);
    assert!(
        paragon_core::corpse_fade(&w, c).is_some(),
        "hiding writes no alpha of the corpse's"
    );
    paragon_core::set_visible(&mut w, c, true, 0.0, 0.0);
    assert_eq!(
        paragon_core::corpse_fade(&w, c),
        None,
        "SetFade(1.0) on the show: drawn whole"
    );
}

/// `CCPlaceable::CacheBodyBagAppearanceType` 0x0074CB30: the bag keeps the appearance of its creature (+0x664) as it is at the first ask
/// (+0x668 at 0), not as it is made; a creature gone by then gives 0, which stays.
#[test]
fn cache_body_bag_appearance_type_0x0074cb30_takes_the_creatures_appearance_at_the_first_ask() {
    use paragon_core::doors::{BODY_BAG_APPEARANCE, cache_body_bag_appearance_type};
    /// Fixture: made as.
    const MADE_AS: i32 = 7;
    /// Fixture: at first ask.
    const AT_FIRST_ASK: i32 = 9;
    /// Fixture: later.
    const LATER: i32 = 4;
    /// Fixture: An id no object has.
    const GONE: i32 = 0x7fff_0000;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(c).unwrap().appearance = MADE_AS;
    let bag = w.add(paragon_core::ObjectType::Placeable, "bag", "bag", area, [0.0; 3]);
    w.get_mut(bag).unwrap().state.insert("body_bag_of", c as i32);
    assert_eq!(
        w.get(bag).unwrap().state.get(BODY_BAG_APPEARANCE),
        None,
        "nothing is cached before an ask"
    );
    w.get_mut(c).unwrap().appearance = AT_FIRST_ASK;
    cache_body_bag_appearance_type(&mut w, bag, None);
    assert_eq!(w.get(bag).unwrap().state.get(BODY_BAG_APPEARANCE), Some(&AT_FIRST_ASK));
    w.get_mut(c).unwrap().appearance = LATER;
    cache_body_bag_appearance_type(&mut w, bag, None);
    assert_eq!(
        w.get(bag).unwrap().state.get(BODY_BAG_APPEARANCE),
        Some(&AT_FIRST_ASK),
        "kept"
    );
    let orphan = w.add(paragon_core::ObjectType::Placeable, "bag2", "bag2", area, [0.0; 3]);
    w.get_mut(orphan).unwrap().state.insert("body_bag_of", GONE);
    cache_body_bag_appearance_type(&mut w, orphan, None);
    assert_eq!(w.get(orphan).unwrap().state.get(BODY_BAG_APPEARANCE), Some(&0));
}

/// `CCPlaceable::CacheBodyBagAppearanceType` (0x0074CB30): the creature the asker passes is taken before the bag's own (0x0074CB43),
/// and only the appearance row's word is kept (the 16-bit store at 0x0074CB5B).
#[test]
fn cache_body_bag_appearance_type_0x0074cb30_takes_the_creature_passed_and_its_word() {
    use paragon_core::doors::{BODY_BAG_APPEARANCE, cache_body_bag_appearance_type};
    /// Fixture: an appearance past a word, whose low word is `WORD`.
    const WIDE: i32 = 0x0001_0003;
    /// Fixture: `WIDE`'s low word.
    const WORD: i32 = 3;
    /// Fixture: the held creature's appearance.
    const HELD: i32 = 9;
    let (mut w, area) = world();
    let held = creature(&mut w, area, 0, [0.0; 3]);
    let passed = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(held).unwrap().appearance = HELD;
    w.get_mut(passed).unwrap().appearance = WIDE;
    let bag = w.add(paragon_core::ObjectType::Placeable, "bag", "bag", area, [0.0; 3]);
    w.get_mut(bag).unwrap().state.insert("body_bag_of", held as i32);
    cache_body_bag_appearance_type(&mut w, bag, Some(passed));
    assert_eq!(w.get(bag).unwrap().state.get(BODY_BAG_APPEARANCE), Some(&WORD));
}
