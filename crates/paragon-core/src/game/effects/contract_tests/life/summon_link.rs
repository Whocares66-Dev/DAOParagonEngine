//! Summon links and interface screen targets.

use super::*;

/// A summon link (type 0x3F1) holding the objects given.
fn link(id: i32, objects: Vec<u32>) -> EffectData {
    EffectData {
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            objects,
            ..Default::default()
        }),
        ..fx(id, crate::game::effects::holder::SUMMON_LINK, DURATION_PERMANENT)
    }
}

/// When the interface asks a creature's summon link object, the effects holder shall answer the first object of its one
/// summon link, and OBJECT_INVALID for no link, two, or one without objects. [`CCCreature::GetSummonEffectObject`
/// 0x006BCE50: 0x006BCEF9, 0x006BCF04, 0x006BCF18; `CDataArrays::GetObject` 0x00A5A2B0 past the end, 0x00A5A2D9]
#[test]
fn a_summons_link_object_is_its_one_links_first_object() {
    use crate::game::effects::holder::summon_effect_object;
    struct Case {
        case: &'static str,
        effects: Vec<EffectData>,
        answer: u32,
    }
    #[rustfmt::skip]
    let cases: [Case; 5] = [
        Case { case: "one link among others", effects: vec![fx(2, 4, 3), link(1, vec![42, 7]), fx(3, 5, 3)], answer: 42 },
        Case { case: "no link", effects: vec![fx(2, 4, 3)], answer: OBJECT_INVALID },
        Case { case: "no effects", effects: vec![], answer: OBJECT_INVALID },
        Case { case: "two links", effects: vec![link(1, vec![42]), link(2, vec![43])], answer: OBJECT_INVALID },
        Case { case: "one link without objects", effects: vec![link(1, vec![])], answer: OBJECT_INVALID },
    ];
    for Case { case, effects, answer } in cases {
        assert_eq!(summon_effect_object(&effects), answer, "{case}");
    }
}

/// When the interface opens its screens in the GUI mode on a summoned controlled pool member, the effects holder shall
/// have them opened on its link's object, and on the creature itself otherwise. [`SelectDefaultCharacter` 0x0060C890:
/// 0x0060C8F2, 0x0060C902, 0x0060C906-0x0060C910; `RefreshPoolMemberState` 0x006BBCB0: 0x006BBE89]
#[test]
fn a_summons_screens_open_on_its_links_object() {
    use crate::game::effects::holder::{summon_redirect, summon_state};
    const SUMMON: u32 = 7;
    struct Case {
        case: &'static str,
        effects: Vec<EffectData>,
        in_pool: bool,
        gui_mode: bool,
        redirected: Option<u32>,
    }
    #[rustfmt::skip]
    let cases: [Case; 9] = [
        Case { case: "a summon in the GUI mode", effects: vec![link(1, vec![42])], in_pool: true, gui_mode: true, redirected: Some(42) },
        Case { case: "outside the GUI mode", effects: vec![link(1, vec![42])], in_pool: true, gui_mode: false, redirected: None },
        Case { case: "out of the pool", effects: vec![link(1, vec![42])], in_pool: false, gui_mode: true, redirected: None },
        Case { case: "no link", effects: vec![], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "no link but another effect", effects: vec![fx(1, 4, 3)], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "two links", effects: vec![link(1, vec![42]), link(2, vec![43])], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "a link naming the creature itself", effects: vec![link(1, vec![SUMMON])], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "a link without objects", effects: vec![link(1, vec![])], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "a link to OBJECT_INVALID", effects: vec![link(1, vec![OBJECT_INVALID])], in_pool: true, gui_mode: true, redirected: None },
    ];
    for Case {
        case,
        effects,
        in_pool,
        gui_mode,
        redirected,
    } in cases
    {
        assert_eq!(
            summon_redirect(&effects, SUMMON, in_pool, gui_mode),
            redirected,
            "{case}"
        );
    }
    let missing = summon_state(&[link(1, vec![])], SUMMON);
    assert!(missing.is_summoned, "a link without objects still marks a summon");
    assert_eq!(missing.summoned_creature, Some(OBJECT_INVALID));
    assert_eq!(
        summon_redirect(&[link(1, vec![42])], 42, true, true),
        None,
        "the link's own object is no summon"
    );
}
