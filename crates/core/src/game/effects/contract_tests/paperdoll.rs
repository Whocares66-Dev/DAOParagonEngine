//! The effects' requirements: what the paperdoll's figure is given of the hero's visuals
//! (`GUI::CopyEquipmentToPaperCreature` 0x007B8950).

use crate::game::effects::paperdoll::{
    FIRE_CRUST_APPEARANCE, FIRE_CRUST_ROW, PAPER_COPY_FLAGS, PAPER_PRESIMULATE, PaperEmitter, paper_copy_flags,
    paper_emitter, paperdoll_effect_rows,
};

/// When the interface dresses the paperdoll, the paperdoll shall immediately give the figure the hero's visual rows
/// marked ShowInPaperDoll, in the hero's order, and for appearance 0x1C the hero's fire crust.
/// [GUI::CopyEquipmentToPaperCreature 0x007B8950: 0x007B89D5, 0x007B8A9F, 0x007B8AF2, 0x007B8B3F]
#[test]
fn the_paperdoll_figure_wears_the_heros_marked_visuals_and_the_crust_for_its_appearance() {
    const CRUST: i32 = FIRE_CRUST_APPEARANCE;
    const OTHER: i32 = FIRE_CRUST_APPEARANCE + 1;
    const FIRE: i64 = FIRE_CRUST_ROW;
    struct Case(&'static str, &'static [i64], bool, i32, &'static [i64]);
    // (case, the hero's rows, every row marked (else 1087 and 7 alone), the figure's appearance, the figure's rows)
    let cases = [
        Case("a hero with none: none, not even the crust", &[], true, CRUST, &[]),
        Case("a hero with none, another appearance", &[], true, 1, &[]),
        Case(
            "the marked rows in order, repeats kept",
            &[3006, 1087, 55, 1087, 7],
            false,
            1,
            &[1087, 1087, 7],
        ),
        Case(
            "appearance 0x1C: the unmarked crust too",
            &[1087, FIRE],
            false,
            CRUST,
            &[1087, FIRE],
        ),
        Case(
            "another appearance: no unmarked crust",
            &[1087, FIRE],
            false,
            OTHER,
            &[1087],
        ),
        Case("appearance 1: no unmarked crust", &[1087, FIRE], false, 1, &[1087]),
        Case(
            "appearance 0x1C: no crust the hero lacks",
            &[1087],
            true,
            CRUST,
            &[1087],
        ),
        Case(
            "appearance 0x1C, nothing marked, no crust: none",
            &[55],
            false,
            CRUST,
            &[],
        ),
        Case("a marked crust for any appearance", &[FIRE], true, 1, &[FIRE]),
        Case("nothing marked: none", &[3006, 55, FIRE], false, 1, &[]),
    ];
    for Case(case, hero_rows, all_marked, appearance, figure) in cases {
        let marked = |r: i64| all_marked || r == 1087 || r == 7;
        assert_eq!(paperdoll_effect_rows(hero_rows, marked, appearance), figure, "{case}");
    }
}

/// When the paperdoll copies an effect onto the figure, it shall immediately set 0x3020 on the copy's model flags, its
/// own kept, so the copy is stepped by the real clock. [0x007B8950 at 0x007B8BD2, Object::GetFrameDelta 0x005502D0]
#[test]
fn a_paperdoll_copy_is_flagged_to_play_on_the_real_clock() {
    use crate::rendering::scene_object::{ANIMATION_SPEED, SHOWN, frame_delta};
    // (case, the copy's own flags, after)
    let cases = [
        ("no flags of its own", 0, PAPER_COPY_FLAGS),
        ("its own kept", SHOWN, SHOWN | PAPER_COPY_FLAGS),
        ("set already", PAPER_COPY_FLAGS, PAPER_COPY_FLAGS),
    ];
    for (case, own, after) in cases {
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

/// When the paperdoll copies an effect onto the figure, it shall immediately hide each burst emitter, the ones a burst
/// event arms, and presimulate every other for 2 s. [0x007B8950: 0x007B8C7A-0x007B8CCF, TriggerEmitterBurst 0x00549800]
#[test]
fn a_paperdoll_copy_hides_its_burst_emitters_and_presimulates_the_rest() {
    use crate::rendering::visual_effect::clip::{BURST_EMIT_TYPE, trigger_emitter_burst};
    // (case, the emit type, what the copy does)
    let cases = [
        ("a burst emitter is hidden", BURST_EMIT_TYPE, PaperEmitter::Hidden),
        (
            "the rate emitter is presimulated",
            0,
            PaperEmitter::Presimulated(PAPER_PRESIMULATE),
        ),
        (
            "type 2 is presimulated",
            2,
            PaperEmitter::Presimulated(PAPER_PRESIMULATE),
        ),
        (
            "type 4 is presimulated",
            4,
            PaperEmitter::Presimulated(PAPER_PRESIMULATE),
        ),
        (
            "the last type is presimulated",
            u32::MAX,
            PaperEmitter::Presimulated(PAPER_PRESIMULATE),
        ),
    ];
    for (case, emit_type, done) in cases {
        assert_eq!(paper_emitter(emit_type), done, "{case}");
    }
    assert_eq!(BURST_EMIT_TYPE, 1, "the emit type +0x414 compared at 0x007B8C7A");
    assert_eq!(PAPER_PRESIMULATE, 2.0, "the float at 0x00AE1998");
    let types = [0u32, 1, 2, 1];
    let armed: Vec<usize> = trigger_emitter_burst(types.iter().map(|&t| (t, "spark")), "").collect();
    let hidden: Vec<usize> = (0..types.len())
        .filter(|&at| paper_emitter(types[at]) == PaperEmitter::Hidden)
        .collect();
    assert_eq!(hidden, armed);
    assert_eq!(hidden, [1, 3]);
}
