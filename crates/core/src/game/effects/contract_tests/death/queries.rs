use super::*;
use crate::game::effects::animation::TYPE_PARALYZE;

/// When a script asks HasDeathEffect of a creature, the effects holder shall immediately answer 1 only when its top
/// effect is a valid death-duration one and, with an int above 0, its flag 3 is 1. [HasDeathEffect 0x00668A20:
/// 0x00668B85-0x00668B90; HasTopDeathEffect 0x0079F4A0: 0x0079F4B4, 0x0079F4BA, 0x0079F4C0, 0x0079F4D5]
#[test]
fn has_death_effect_answers_for_a_valid_death_on_top() {
    struct Case {
        case: &'static str,
        effects: fn() -> Vec<EffectData>,
        flag: i32,
        answer: i32,
    }
    #[rustfmt::skip]
    const CASES: [Case; 17] = [
        Case { case: "no effect", effects: Vec::new, flag: 0, answer: 0 },
        Case { case: "no effect with an animation priority", effects: || vec![visual_of_priority_0()], flag: 0, answer: 0 },
        Case { case: "a death of another duration", effects: || vec![death_of_duration(DURATION_TEMPORARY)], flag: 0, answer: 0 },
        Case { case: "a death of another duration, the flag asked", effects: || vec![death_of_duration(DURATION_TEMPORARY)], flag: 1, answer: 0 },
        Case { case: "an invalid death on top", effects: || vec![death_of(true, Some(1))], flag: 0, answer: 0 },
        Case { case: "an invalid top over a valid death", effects: || vec![death_of(false, Some(1)), death_of(true, Some(1))], flag: 0, answer: 0 },
        Case { case: "an invalid top over a valid death, the flag asked", effects: || vec![death_of(false, Some(1)), death_of(true, Some(1))], flag: 1, answer: 0 },
        Case { case: "a valid death, no flag", effects: || vec![death_of(false, None)], flag: 0, answer: 1 },
        Case { case: "a valid death, flag 3 of 2, not asked", effects: || vec![death_of(false, Some(2))], flag: 0, answer: 1 },
        Case { case: "a valid death, flag 3 of 1, asked", effects: || vec![death_of(false, Some(1))], flag: 1, answer: 1 },
        Case { case: "a valid death, flag 3 of 0, asked", effects: || vec![death_of(false, Some(0))], flag: 1, answer: 0 },
        Case { case: "a valid death, flag 3 of 2, asked", effects: || vec![death_of(false, Some(2))], flag: 1, answer: 0 },
        Case { case: "a valid death, no flags, asked", effects: || vec![death_of(false, None)], flag: 1, answer: 0 },
        Case { case: "a valid death, its flags too short, asked", effects: || vec![short_flags()], flag: 1, answer: 0 },
        Case { case: "the later of equal deaths decides", effects: || vec![death_of(true, None), death_of(false, Some(1))], flag: 1, answer: 1 },
        Case { case: "the later of equal deaths, its flag 0, decides", effects: || vec![death_of(false, Some(1)), death_of(false, Some(0))], flag: 1, answer: 0 },
        Case { case: "an effect of higher priority hides the death", effects: || vec![death_of(false, Some(1)), paralysis_1000()], flag: 0, answer: 0 },
    ];
    for Case {
        case,
        effects,
        flag,
        answer,
    } in CASES
    {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        *w.effects_mut(c).unwrap() = effects().into();
        assert_eq!(has_death_effect(&mut w, c, flag), answer, "{case}");
    }
}

/// A death-duration effect of type 7, its validity and its flag 3 as given.
fn death_of(invalid: bool, flag3: Option<i32>) -> EffectData {
    let mut e = EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        invalid,
        ..EffectData::default()
    };
    if let Some(v) = flag3 {
        e.engine.set(crate::game::effects::death::DEATH_RAISED_MARK, v);
    }
    e
}

fn death_of_duration(duration_type: i32) -> EffectData {
    let mut e = death_of(false, Some(1));
    e.duration_type = duration_type;
    e.priority = DEATH_PRIORITY;
    e
}

fn short_flags() -> EffectData {
    let mut e = death_of(false, None);
    e.engine
        .set_flags(vec![1; crate::game::effects::death::DEATH_RAISED_MARK.index()]);
    e
}

fn visual_of_priority_0() -> EffectData {
    EffectData {
        kind: TYPE_VISUAL_EFFECT,
        duration_type: DURATION_TEMPORARY,
        ..EffectData::default()
    }
}

fn paralysis_1000() -> EffectData {
    EffectData {
        kind: TYPE_PARALYZE,
        duration_type: DURATION_TEMPORARY,
        priority: 1000,
        ..EffectData::default()
    }
}
