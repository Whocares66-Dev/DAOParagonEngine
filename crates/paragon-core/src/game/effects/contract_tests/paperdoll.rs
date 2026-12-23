//! The effects' requirements: what the paperdoll's figure is given of the hero's visuals
//! (`GUI::CopyEquipmentToPaperCreature` 0x007B8950).

use crate::game::effects::paperdoll::{
    FIRE_CRUST_APPEARANCE, FIRE_CRUST_ROW, PAPER_COPY_FLAGS, PAPER_PRESIMULATE, PaperEmitter, paper_copy_flags,
    paper_emitter, paperdoll_effect_rows, shown_effects,
};

/// When the interface dresses the paperdoll, the paperdoll shall immediately give the figure the hero's visual rows
/// marked ShowInPaperDoll, in the hero's order, and for appearance 0x1C the hero's fire crust.
/// [GUI::CopyEquipmentToPaperCreature 0x007B8950: 0x007B89D5, 0x007B8A9F, 0x007B8AF2, 0x007B8B3F]
#[test]
fn the_paperdoll_figure_wears_the_heros_marked_visuals_and_the_crust_for_its_appearance() {
    const CRUST: i32 = FIRE_CRUST_APPEARANCE;
    const OTHER: i32 = FIRE_CRUST_APPEARANCE + 1;
    const FIRE: i64 = FIRE_CRUST_ROW;
    struct Case {
        case: &'static str,
        hero_rows: &'static [i64],
        all_marked: bool,
        appearance: i32,
        figure: &'static [i64],
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "a hero with none: none, not even the crust", hero_rows: &[], all_marked: true, appearance: CRUST, figure: &[] },
        Case { case: "a hero with none, another appearance", hero_rows: &[], all_marked: true, appearance: 1, figure: &[] },
        Case { case: "the marked rows in order, repeats kept", hero_rows: &[3006, 1087, 55, 1087, 7], all_marked: false, appearance: 1, figure: &[1087, 1087, 7] },
        Case { case: "appearance 0x1C: the unmarked crust too", hero_rows: &[1087, FIRE], all_marked: false, appearance: CRUST, figure: &[1087, FIRE] },
        Case { case: "another appearance: no unmarked crust", hero_rows: &[1087, FIRE], all_marked: false, appearance: OTHER, figure: &[1087] },
        Case { case: "appearance 1: no unmarked crust", hero_rows: &[1087, FIRE], all_marked: false, appearance: 1, figure: &[1087] },
        Case { case: "appearance 0x1C: no crust the hero lacks", hero_rows: &[1087], all_marked: true, appearance: CRUST, figure: &[1087] },
        Case { case: "appearance 0x1C, nothing marked, no crust: none", hero_rows: &[55], all_marked: false, appearance: CRUST, figure: &[] },
        Case { case: "a marked crust for any appearance", hero_rows: &[FIRE], all_marked: true, appearance: 1, figure: &[FIRE] },
        Case { case: "nothing marked: none", hero_rows: &[3006, 55, FIRE], all_marked: false, appearance: 1, figure: &[] },
    ];
    for Case {
        case,
        hero_rows,
        all_marked,
        appearance,
        figure,
    } in cases
    {
        let marked = |r: i64| all_marked || r == 1087 || r == 7;
        let effects = shown_effects(hero_rows);
        assert_eq!(
            paperdoll_effect_rows(Some(&effects), marked, appearance),
            figure,
            "{case}"
        );
    }
}

/// When the paperdoll copies an effect onto the figure, the paperdoll shall immediately set 0x3020 on the copy's model
/// flags, its own kept, so the copy is stepped by the real clock. [0x007B8950 at 0x007B8BD2, Object::GetFrameDelta
/// 0x005502D0]
#[test]
fn a_paperdoll_copy_is_flagged_to_play_on_the_real_clock() {
    use crate::rendering::scene_object::{ANIMATION_SPEED, SHOWN, frame_delta};
    struct Case {
        case: &'static str,
        own: u32,
        after: u32,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "no flags of its own", own: 0, after: PAPER_COPY_FLAGS },
        Case { case: "its own kept", own: SHOWN, after: SHOWN | PAPER_COPY_FLAGS },
        Case { case: "set already", own: PAPER_COPY_FLAGS, after: PAPER_COPY_FLAGS },
    ];
    for Case { case, own, after } in cases {
        assert_eq!(paper_copy_flags(own), after, "{case}");
    }
    assert_eq!(
        frame_delta(0, 0.0, 0.25, ANIMATION_SPEED),
        0.0,
        "unflagged: the game's clock, standing"
    );
    assert_eq!(
        frame_delta(paper_copy_flags(0), 0.0, 0.25, ANIMATION_SPEED),
        0.25,
        "flagged: the real clock"
    );
}

/// When the paperdoll copies an effect onto the figure, the paperdoll shall immediately hide each burst emitter, the
/// ones a burst event arms, and presimulate every other for 2 s. [0x007B8950: 0x007B8C7A-0x007B8CCF,
/// TriggerEmitterBurst 0x00549800]
#[test]
fn a_paperdoll_copy_hides_its_burst_emitters_and_presimulates_the_rest() {
    use crate::rendering::visual_effect::clip::{BURST_EMIT_TYPE, trigger_emitter_burst};
    struct Case {
        case: &'static str,
        emit_type: u32,
        done: PaperEmitter,
    }
    #[rustfmt::skip]
    let cases: [Case; 5] = [
        Case { case: "a burst emitter is hidden", emit_type: BURST_EMIT_TYPE, done: PaperEmitter::Hidden },
        Case { case: "the rate emitter is presimulated", emit_type: 0, done: PaperEmitter::Presimulated(PAPER_PRESIMULATE) },
        Case { case: "type 2 is presimulated", emit_type: 2, done: PaperEmitter::Presimulated(PAPER_PRESIMULATE) },
        Case { case: "type 4 is presimulated", emit_type: 4, done: PaperEmitter::Presimulated(PAPER_PRESIMULATE) },
        Case { case: "the last type is presimulated", emit_type: u32::MAX, done: PaperEmitter::Presimulated(PAPER_PRESIMULATE) },
    ];
    for Case { case, emit_type, done } in cases {
        assert_eq!(paper_emitter(emit_type), done, "{case}");
    }
    assert_eq!(BURST_EMIT_TYPE, 1, "the emit type +0x414 compared at 0x007B8C7A");
    assert_eq!(PAPER_PRESIMULATE, 2.0, "the float at 0x00AE1998");
    let types = [0u32, 1, 2, 1];
    let armed: Vec<usize> = trigger_emitter_burst(types.iter().map(|&t| (t, "spark")).enumerate(), "").collect();
    let hidden: Vec<usize> = (0..types.len())
        .filter(|&at| paper_emitter(types[at]) == PaperEmitter::Hidden)
        .collect();
    assert_eq!(hidden, armed);
    assert_eq!(hidden, [1, 3]);
}

#[test]
fn item_builtin_vfx_rows_keeps_equipped_property_visuals_and_drops_added_or_state_visuals() {
    use crate::game::effects::hand_items::{GHOST_ABILITY, GHOST_VFX, STEALTH_ABILITY, STEALTH_VFX};
    use crate::game::effects::paperdoll::item_builtin_vfx_rows;
    use crate::game::effects::visuals::VISUAL_ROW;
    use crate::game::effects::{DURATION_EQUIPPED, DURATION_PERMANENT, EffectData, EffectList, Visual};

    let make = |id: i32, duration_type: i32, ability: i32, row: i32, visual: Visual, invalid: bool| {
        let mut e = EffectData {
            id,
            duration_type,
            ability,
            visual,
            invalid,
            ..Default::default()
        };
        e.engine.set(VISUAL_ROW, row);
        e
    };

    let effects: EffectList = [
        // Built-in Wintersbreath Cold VFX (passive property 10021 -> row 1068): kept.
        make(1, DURATION_EQUIPPED, 10021, 1068, Visual::Made, false),
        // Added spell buff via AddItemVisualEffect (Flaming Weapons -> row 1067): dropped.
        make(2, DURATION_PERMANENT, 0, 1067, Visual::Made, false),
        // Hand-item stealth crust: dropped.
        make(3, DURATION_EQUIPPED, STEALTH_ABILITY, STEALTH_VFX, Visual::Made, false),
        // Hand-item ghost crust: dropped.
        make(4, DURATION_EQUIPPED, GHOST_ABILITY, GHOST_VFX, Visual::Made, false),
        // Built-in elemental rune / on-hit property (4001 -> row 1067): kept.
        make(5, DURATION_EQUIPPED, 4001, 1067, Visual::Made, false),
        // Invalid or not-yet-started property VFX: dropped.
        make(6, DURATION_EQUIPPED, 10019, 90180, Visual::Made, true),
        make(7, DURATION_EQUIPPED, 10019, 90180, Visual::None, false),
    ]
    .into_iter()
    .collect();

    assert_eq!(item_builtin_vfx_rows(Some(&effects)), vec![1068, 1067]);
    assert_eq!(item_builtin_vfx_rows(None), Vec::<i64>::new());
}
