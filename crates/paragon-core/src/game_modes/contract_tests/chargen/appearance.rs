//! Character creation's appearance page and the conditions for rebuilding its paper creature.

use super::*;
use crate::game_modes::chargen::gui_char_gen::{
    AppearanceSceneStep, handle_message_char_gen_start_appearance_scene_message as start_scene, has_saved_player_morph,
    rebuild_paper_creature,
};

/// When the appearance page starts, the character creation screen shall immediately reset the head and forget the
/// save's, begin it over only forward (1) unseeded (0), and make the sliders again. [CharGenStartAppearanceScene
/// 0x00739D20: 0x00739E44, 0x00739E4F, 0x00739E5B, 0x00739E64, 0x00739E7A, 0x00739E99, 0x0073A0B1]
#[test]
fn the_appearance_page_resets_the_head_begins_over_only_forward_unseeded_then_makes_the_sliders() {
    use AppearanceSceneStep::*;
    // (case, word 1, word 2, the steps)
    struct Case<'a> {
        case: &'a str,
        forward: i32,
        seeded: i32,
        steps: &'a [AppearanceSceneStep],
    }
    fn row<'a>(case: &'a str, forward: i32, seeded: i32, steps: &'a [AppearanceSceneStep]) -> Case<'a> {
        Case {
            case,
            forward,
            seeded,
            steps,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("forward, unseeded", 1, 0, &[ResetHead, ClearPlayerCharMorph, BeginOver, MakeSliders]),
        row("back", 0, 0, &[ResetHead, ClearPlayerCharMorph, MakeSliders]),
        row("word 1 is 2", 2, 0, &[ResetHead, ClearPlayerCharMorph, MakeSliders]),
        row("word 1 is -1", -1, 0, &[ResetHead, ClearPlayerCharMorph, MakeSliders]),
        row("forward, seeded", 1, 1, &[ResetHead, ClearPlayerCharMorph, MakeSliders]),
        row("forward, word 2 -1", 1, -1, &[ResetHead, ClearPlayerCharMorph, MakeSliders]),
        row("back, seeded", 0, 1, &[ResetHead, ClearPlayerCharMorph, MakeSliders]),
    ];
    for Case {
        case,
        forward,
        seeded,
        steps,
    } in cases
    {
        assert_eq!(start_scene(forward, seeded), steps, "{case}");
    }
}

/// When a choice remakes the paper creature, the character creation screen shall immediately make it only with a
/// paperdoll and its creature and no head bytes in the save, asked last. [RebuildPaperCreature 0x007356F0: 0x0073570C,
/// 0x00735712, 0x00735716, 0x0073571D, 0x00735735; HasSavedPlayerMorph 0x007FEF20: 0x007FEF3C, 0x007FEF5C, GetListCount
/// 0x004DB2A0, 0x007FEF67, 0x007FEF69]
#[test]
fn the_paper_creature_is_made_again_only_where_the_save_holds_no_head() {
    /// A gate's case: its name, the paperdoll there, its creature there.
    struct Gate {
        case: &'static str,
        doll: Doll,
        creature: Is,
    }

    /// A save's case: its name, the hero's head field, whether the paper creature is made again.
    struct Save {
        case: &'static str,
        field: Option<&'static [u8]>,
        made_again: Is,
    }
    #[rustfmt::skip]
    let saves = [
        Save { case: "no hero record or no field", field: None, made_again: Is::Yes, },
        Save { case: "a field emptied", field: Some(&[]), made_again: Is::Yes, },
        Save { case: "one byte", field: Some(&[0]), made_again: Is::No, },
        Save { case: "four bytes", field: Some(&[0; 4]), made_again: Is::No, },
        Save { case: "bytes that are no morph", field: Some(b"not a morph"), made_again: Is::No, },
        Save { case: "a head", field: Some(&[7; 300]), made_again: Is::No, },
    ];
    for Save {
        case,
        field,
        made_again,
    } in saves
    {
        let made = rebuild_paper_creature(true, true, || has_saved_player_morph(field));
        assert_eq!(Is::of(made), made_again, "{case}");
    }
    #[rustfmt::skip]
    let gates = [
        Gate { case: "no paperdoll", doll: Doll::Without, creature: Is::Yes, },
        Gate { case: "no creature", doll: Doll::With, creature: Is::No, },
        Gate { case: "neither", doll: Doll::Without, creature: Is::No, },
    ];
    for Gate { case, doll, creature } in gates {
        let made = rebuild_paper_creature(doll.is_there(), creature == Is::Yes, || {
            panic!("{case}: the save is not asked")
        });
        assert!(!made, "{case}");
    }
}
