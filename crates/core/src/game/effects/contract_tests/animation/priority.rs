//! Which effect owns the holder's animation.

use super::*;
use crate::game::effects::animation::remove_effect;

/// The id of the effect that owns the creature's animation.
fn top_id(w: &World, c: u32) -> Option<i32> {
    top_animation_effect(w.effects(c).unwrap()).map(|e| e.id)
}

/// One case of the top: the effects listed, in order, and the id of the top.
struct TopCase {
    case: &'static str,
    effects: Vec<EffectData>,
    top: Option<i32>,
}

/// Whenever an object lists effects, the effect list shall immediately give its animation to the effect of highest
/// animation priority above 0, the later of equals. [EffectList::AddEffect 0x00A64900, FindTopAnimationEffect
/// 0x00A64640: the scan from the back and the `JLE` at 0x00A6469E]
#[test]
fn the_top_is_the_highest_priority_above_0_the_later_of_equals() {
    // The same through the script's applies.
    const LOW: i32 = 1502;
    const EQUAL: i32 = 1501;
    const UNRANKED: i32 = 1503;
    const ROWS: Tables = Tables {
        ints: &[
            (136, "Priority", SCRIPTED, 5),
            (136, "Animation", SCRIPTED, 300),
            (136, "Priority", EQUAL, 5),
            (136, "Animation", EQUAL, 301),
            (136, "Priority", LOW, 3),
            (136, "Animation", LOW, 302),
            (136, "Priority", UNRANKED, 0),
            (136, "Animation", UNRANKED, 303),
        ],
        ..Tables::NONE
    };
    struct Case {
        case: &'static str,
        kind: i32,
        duration_type: i32,
        after: Option<i32>,
    }

    let death = EffectData {
        duration_type: DURATION_DEATH,
        ..ranked(1, LOOP_ROW, 0)
    };
    let paralysis = EffectData {
        id: 2,
        kind: TYPE_PARALYZE,
        priority: PARALYZE_PRIORITY,
        ..EffectData::default()
    };
    let invalid = EffectData {
        invalid: true,
        ..ranked(2, LOOP_ROW, 9)
    };
    #[rustfmt::skip]
    let cases = [
        TopCase { case: "an empty list has none", effects: vec![], top: None },
        TopCase { case: "0 or below owns nothing", effects: vec![ranked(1, LOOP_ROW, 0), ranked(2, LOOP_ROW, -4)], top: None },
        TopCase { case: "the one above 0", effects: vec![ranked(1, LOOP_ROW, 1), ranked(2, LOOP_ROW, -4)], top: Some(1) },
        TopCase { case: "no animation ranks 0", effects: vec![ranked(1, LOOP_ROW, 2), ranked(2, 0, 9)], top: Some(1) },
        TopCase { case: "a lower one listed later", effects: vec![ranked(1, LOOP_ROW, 5), ranked(2, LOOP_ROW, 3)], top: Some(1) },
        TopCase { case: "the later of equals", effects: vec![ranked(1, LOOP_ROW, 5), ranked(2, LOOP_ROW, 5)], top: Some(2) },
        TopCase { case: "a death's 999 over a later 998", effects: vec![death, paralysis], top: Some(1) },
        TopCase { case: "one made invalid after its listing", effects: vec![ranked(1, LOOP_ROW, 5), invalid], top: Some(2) },
    ];
    for TopCase { case, effects, top } in cases {
        let (w, c) = listing(effects);
        assert_eq!(top_id(&w, c), top, "{case}");
    }
    let (mut w, c) = holder("");
    #[rustfmt::skip]
    let applies: [Case; 5] = [
        Case { case: "priority 0 owns nothing", kind: UNRANKED, duration_type: DURATION_PERMANENT, after: None },
        Case { case: "a row of priority 5 takes it", kind: SCRIPTED, duration_type: DURATION_PERMANENT, after: Some(SCRIPTED) },
        Case { case: "a lower priority does not take it", kind: LOW, duration_type: DURATION_PERMANENT, after: Some(SCRIPTED) },
        Case { case: "the later of equals takes it", kind: EQUAL, duration_type: DURATION_PERMANENT, after: Some(EQUAL) },
        Case { case: "a death-duration effect ranks 999", kind: TYPE_DEATH, duration_type: DURATION_DEATH, after: Some(TYPE_DEATH) },
    ];
    for Case {
        case,
        kind,
        duration_type,
        after,
    } in applies
    {
        apply_kind(&mut w, Some(&ROWS), c, kind, duration_type, 0.0);
        assert_eq!(top(&w, c), after, "applied: {case}");
    }
}

/// One case of an effect's rank: its type, duration type, animation and stored priority, and the rank.
struct RankCase {
    case: &'static str,
    kind: i32,
    duration_type: i32,
    animation: i32,
    priority: i32,
    rank: i32,
}

/// When the effect list ranks an effect, the effect list shall immediately rank a death-duration effect 999, a scripted
/// type with no animation 0, and any other at its stored priority. [CGameEffect::GetAnimationPriority 0x00A65380:
/// 0x00A65386, 0x00A65395; the paralysis handler's 998 at 0x007A05D0]
#[test]
fn an_effects_rank_is_its_stored_priority_a_death_999_a_scripted_type_without_animation_0() {
    #[rustfmt::skip]
    let cases = [
        RankCase { case: "the overwhelm's row", kind: OVERWHELMING, duration_type: DURATION_TEMPORARY, animation: 2019, priority: 10, rank: 10 },
        RankCase { case: "the knockdown's row", kind: KNOCKDOWN, duration_type: DURATION_TEMPORARY, animation: 148, priority: 981, rank: 981 },
        RankCase { case: "a scripted type with no animation", kind: KNOCKDOWN, duration_type: DURATION_TEMPORARY, animation: 0, priority: 981, rank: 0 },
        RankCase { case: "a death-duration effect", kind: TYPE_DEATH, duration_type: DURATION_DEATH, animation: 250, priority: 0, rank: DEATH_PRIORITY },
        RankCase { case: "a paralysis: its handler's", kind: TYPE_PARALYZE, duration_type: DURATION_TEMPORARY, animation: 0, priority: PARALYZE_PRIORITY, rank: 998 },
        RankCase { case: "a native type with none stored", kind: TYPE_VISUAL_EFFECT, duration_type: DURATION_TEMPORARY, animation: 0, priority: 0, rank: 0 },
    ];
    for RankCase {
        case,
        kind,
        duration_type,
        animation,
        priority,
        rank,
    } in cases
    {
        let e = EffectData {
            kind,
            duration_type,
            animation,
            priority,
            ..EffectData::default()
        };
        assert_eq!(animation_priority(&e), rank, "{case}");
    }
    assert_eq!(
        DEATH_PRIORITY,
        PARALYZE_PRIORITY + 1,
        "a death outranks a paralysis by one"
    );
}

/// When an effect is listed invalid, the effect list shall never make it the top until the top is dropped from the
/// list. [EffectList::AddEffect 0x00A64900, the `JNZ` at 0x00A6492B; EffectList::RemoveEffect 0x00A64840]
#[test]
fn an_effect_listed_invalid_is_not_the_top_until_the_top_is_dropped() {
    const LISTED: i32 = 1;
    const REFUSED: i32 = 2;
    let refused = EffectData {
        invalid: true,
        top_skipped: true,
        ..ranked(REFUSED, 250, 997)
    };
    let (mut w, c) = listing(vec![ranked(LISTED, 250, 997), refused]);
    assert_eq!(
        top_id(&w, c),
        Some(LISTED),
        "the later equal, listed invalid, is passed over"
    );
    w.effects_mut(c).unwrap()[0].invalid = true;
    assert_eq!(
        top_id(&w, c),
        Some(LISTED),
        "a top made invalid after its listing stays the top"
    );
    remove_effect(w.effects_mut(c).unwrap(), 0);
    assert_eq!(
        top_id(&w, c),
        Some(REFUSED),
        "the top dropped: found again over every effect"
    );
}

/// After a removal ends the top outside its holder's update, the effect list shall keep it the top until the holder's
/// next update drops it. [EffectList::RemoveEffect 0x00A64840; the flags pass it over at once, 0x00A646E0]
#[test]
fn an_ended_top_owns_the_animation_until_the_holders_update_drops_it() {
    const LOW: i32 = 1502;
    const LOW_FLAGS: i32 = 0x40;
    const ROWS: Tables = Tables {
        ints: &[
            (136, "Priority", SCRIPTED, 5),
            (136, "Animation", SCRIPTED, 300),
            (136, "Flags", SCRIPTED, SHOWN_FLAGS),
            (136, "Priority", LOW, 3),
            (136, "Animation", LOW, 302),
            (136, "Flags", LOW, LOW_FLAGS),
        ],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&ROWS), c, LOW, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, Some(&ROWS), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    assert_eq!(top(&w, c), Some(SCRIPTED));
    remove_kind(&mut w, c, SCRIPTED);
    assert_eq!(flags(&mut w, Some(&ROWS), c), LOW_FLAGS, "its flags are gone at once");
    assert_eq!(top(&w, c), Some(SCRIPTED), "still the top while it is listed");
    update(&mut w, Some(&ROWS), c);
    assert_eq!(
        top(&w, c),
        Some(LOW),
        "the update that drops it gives the animation to the next"
    );
}
