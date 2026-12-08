use super::*;
use crate::game::effects::DURATION_INSTANT;
use crate::game::effects::engine_adds::{DEATHBLOW_BLOOD_EFFECT, DECAPITATE_BLOOD_VFX, VfxPlace, WEAPON_BLOCKED_VFX};

/// apr_base's `BCanBleed` for `CCCreature::CanBleed` (0x006A3A30): appearance 1 reads 0, appearance 2 reads 1; any
/// other appearance has no row.
const BLEEDING: Tables = Tables {
    ints: &[
        (crate::TABLE_APPEARANCE, "BCanBleed", 1, 0),
        (crate::TABLE_APPEARANCE, "BCanBleed", 2, 1),
    ],
    ..Tables::NONE
};

/// When the host plays a decapitation's blood event on a creature that can bleed, the creature shall immediately place
/// visual row 0x402 on itself, once, making no effect. [OnAnimEventDecapitateVFX 0x006A5C10: CanBleed 0x006A3A30 at
/// 0x006A5C3E, 0x006A5C59-0x006A5C80; CanBleed answers 1 for no row, 0x006A3A55]
#[test]
fn a_decapitation_places_the_blood_on_a_creature_that_bleeds() {
    struct Case {
        case: &'static str,
        appearance: i32,
        placed: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 3] = [
        Case { case: "one that bleeds", appearance: 2, placed: true },
        Case { case: "one that cannot bleed", appearance: 1, placed: false },
        Case { case: "an appearance with no row bleeds", appearance: 9, placed: true },
    ];
    for Case {
        case,
        appearance,
        placed,
    } in CASES
    {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.model_state_mut(c).unwrap().appearance = appearance;
        rule(&mut w, Some(&BLEEDING), |f| {
            crate::game::effects::engine_adds::on_anim_event_decapitate_vfx(f.game.world, f.game.tables, c);
        });
        let places = if placed {
            vec![VfxPlace {
                object: c,
                row: DECAPITATE_BLOOD_VFX,
            }]
        } else {
            Vec::new()
        };
        assert_eq!(w.visuals().places(), places, "{case}");
        assert!(
            w.visuals().played_once().is_empty() && effect_on(&w, c).is_empty(),
            "{case}: no effect"
        );
    }
}

/// When a clip's weapon-blocked event comes to a creature whose model is drawn at level of detail 2 or nearer, the
/// creature shall immediately place visual row 8 on itself, once; a creature drawn farther shall place nothing, and one
/// with no model (level -1) places it. [OnAnimEventWeaponBlocked 0x006A5B70: IsModelLevelAtMost2 0x007C4990 `CMP EAX,
/// 2; SETLE`, the row at 0x006A5BBC]
#[test]
fn a_blocked_weapon_sparks_on_a_creature_drawn_near() {
    for (level, placed) in [(Some(0), true), (Some(2), true), (Some(3), false), (None, true)] {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        if let Some(level) = level {
            w.insert_model_level(c, level);
        }
        crate::game::effects::engine_adds::on_anim_event_weapon_blocked(&mut w, c);
        let places = if placed {
            vec![VfxPlace {
                object: c,
                row: WEAPON_BLOCKED_VFX,
            }]
        } else {
            Vec::new()
        };
        assert_eq!(w.visuals().places(), places, "level {level:?}");
    }
}

/// When the host plays a deathblow's blood event on a creature that can bleed, the creature shall immediately apply
/// itself an instant visual effect of its own, its row the text's number or 0x3F7. [OnAnimEventDeathblowDamage
/// 0x006A62F0: 0x006A632E, 0x006A6336, 0x006A635D, 0x006A638C-0x006A63D5; ForScript_StringToInt 0x004C0950]
#[test]
fn a_deathblows_blood_is_an_instant_visual_of_the_creatures_own() {
    struct Case {
        case: &'static str,
        appearance: i32,
        text: &'static str,
        row: Option<i32>,
    }
    #[rustfmt::skip]
    const CASES: [Case; 8] = [
        Case { case: "an empty text", appearance: 2, text: "", row: Some(DEATHBLOW_BLOOD_EFFECT) },
        Case { case: "words", appearance: 2, text: "blood", row: Some(DEATHBLOW_BLOOD_EFFECT) },
        Case { case: "a 0", appearance: 2, text: "0", row: Some(DEATHBLOW_BLOOD_EFFECT) },
        Case { case: "a number", appearance: 2, text: "12", row: Some(12) },
        Case { case: "a hex number", appearance: 2, text: "0x10", row: Some(16) },
        Case { case: "an appearance with no row bleeds", appearance: 9, text: "", row: Some(DEATHBLOW_BLOOD_EFFECT) },
        Case { case: "one that cannot bleed", appearance: 1, text: "", row: None },
        Case { case: "one that cannot bleed, a number", appearance: 1, text: "12", row: None },
    ];
    for Case {
        case,
        appearance,
        text,
        row,
    } in CASES
    {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
        w.model_state_mut(c).unwrap().appearance = appearance;
        rule(&mut w, Some(&BLEEDING), |f| {
            crate::game::effects::engine_adds::on_anim_event_deathblow_damage(&mut f.game, c, text);
        });
        let played: Vec<_> = w
            .visuals()
            .played_once()
            .iter()
            .map(|(o, e)| (*o, e.script.ints()[0]))
            .collect();
        assert_eq!(played, row.map(|r| (c, r)).into_iter().collect::<Vec<_>>(), "{case}");
        assert!(effect_on(&w, other).is_empty(), "{case}: on no other");
        if row.is_none() {
            assert!(effect_on(&w, c).is_empty(), "{case}: nothing listed");
            continue;
        }
        let (_, e) = &w.visuals().played_once()[0];
        let shape = (e.kind, e.duration_type, e.duration_ms, e.creator);
        assert_eq!(shape, (TYPE_VISUAL_EFFECT, DURATION_INSTANT, 0, c), "{case}");
        let listed: Vec<_> = effect_on(&w, c).iter().map(|e| (e.kind, e.creator)).collect();
        assert_eq!(listed, [(TYPE_VISUAL_EFFECT, c)], "{case}: listed on itself");
    }
}
