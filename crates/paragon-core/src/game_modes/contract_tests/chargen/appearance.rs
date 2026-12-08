//! Character creation's requirements: the appearance page (`CharGenStartAppearanceScene` 0x00739D20), the head preset's
//! slider and its name (`LoadHeadFromCharFile` 0x007B4210, `WriteCharFile` 0x007BE490), the paper creature made again
//! (`RebuildPaperCreature` 0x007356F0 over `HasSavedPlayerMorph` 0x007FEF20), and a character file's head.

use super::*;
use crate::game_modes::chargen::gui_char_gen::{
    AppearanceSceneStep, handle_message_char_gen_start_appearance_scene_message as start_scene, has_saved_player_morph,
    preset_name, rebuild_paper_creature,
};
use crate::game_modes::chargen::gui_paperdoll::{
    CHAR_FILE_HEADER_SIZE, CHAR_FILE_MAGIC, CHAR_FILE_VERSION, CharFileHead, load_head_from_char_file, preset_index,
};

/// A race and gender's head presets.
fn heads() -> Vec<String> {
    ["A", "B", "C"].map(String::from).to_vec()
}

/// A character file `LoadHeadFromCharFile` takes: headed `GFF V4.0`, one byte longer than its header.
fn char_file() -> Vec<u8> {
    let mut data = [CHAR_FILE_MAGIC, CHAR_FILE_VERSION].concat();
    data.resize(CHAR_FILE_HEADER_SIZE + 1, 0);
    data
}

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

/// When the character file names the slider's preset, the paperdoll shall immediately take the list's entry at the
/// slider cut to a whole number, compared unsigned, "" outside the list. [WriteCharFile 0x007BE490:
/// 0x007BFB0F..0x007BFB2D, 0x007BFB34, 0x007BFB46, 0x007BFB4A, 0x007BFB6E, 0x007BFB81]
#[test]
fn the_preset_named_is_the_entry_at_the_slider_cut_to_a_whole_number() {
    struct Case {
        case: &'static str,
        slider: f32,
        name: &'static str,
    }
    const fn row(case: &'static str, slider: f32, name: &'static str) -> Case {
        Case { case, slider, name }
    }
    const CASES: [Case; 11] = [
        row("0, the first", 0.0, "A"),
        row("a whole number", 1.0, "B"),
        row("the last", 2.0, "C"),
        row("1.6 cut, not rounded", 1.6, "B"),
        row("1.5", 1.5, "B"),
        row("0.5", 0.5, "A"),
        row("2.99", 2.99, "C"),
        row("just below 0 is the first", -0.7, "A"),
        row("-1", -1.0, ""),
        row("-2.5", -2.5, ""),
        row("the list's size", 3.0, ""),
    ];
    let heads = heads();
    for Case { case, slider, name } in CASES {
        assert_eq!(preset_name(&heads, slider), name, "{case}");
    }
    assert_eq!(preset_name(&[], 0.0), "", "an empty list");
    assert_eq!(preset_name(&heads, 7.0), "", "past the list");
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

/// When a character file's head is loaded, the paperdoll shall immediately reset the head, then load a GFF V4.0 file
/// over 0x1C bytes and set the slider at the preset's first exact match. [LoadHeadFromCharFile 0x007B4210: 0x007B425A,
/// 0x007B4292, 0x007B42BD, 0x007B42DD, 0x007B42E6, 0x007B42EC, 0x007B42F8, 0x007B432E, 0x007B438A, 0x007B43CB,
/// 0x007B43DE, 0x007B43F2, 0x007B43FA..0x007B440A]
#[test]
fn a_char_files_head_resets_then_loads_a_gff_v4_file_and_places_the_slider() {
    /// A load's case: its name, the paper creature there, the file, the preset named, the race and gender's list, the
    /// answer.
    struct Load<'a> {
        case: &'static str,
        paper: Is,
        file: Option<&'a [u8]>,
        preset: &'static str,
        list: &'a [String],
        head: CharFileHead,
    }
    fn row<'a>(
        case: &'static str,
        paper: Is,
        file: Option<&'a [u8]>,
        preset: &'static str,
        list: &'a [String],
        head: CharFileHead,
    ) -> Load<'a> {
        Load {
            case,
            paper,
            file,
            preset,
            list,
            head,
        }
    }

    assert_eq!(
        (CHAR_FILE_HEADER_SIZE, &CHAR_FILE_MAGIC, &CHAR_FILE_VERSION),
        (0x1C, b"GFF ", b"V4.0")
    );
    let good = char_file();
    let mut magic = good.clone();
    magic[3] = b'2';
    let mut version = good.clone();
    version[4..8].copy_from_slice(b"V3.2");
    let twice: Vec<String> = ["A", "B", "B"].map(String::from).to_vec();
    let heads = heads();
    let (yes, no) = (Is::Yes, Is::No);
    let loaded = |preset_at| CharFileHead::Loaded { preset_at };
    #[rustfmt::skip]
    let cases = [
        row("no paper creature", no, Some(&good), "B", &heads, CharFileHead::Untouched),
        row("no paper creature, no file", no, None, "B", &heads, CharFileHead::Untouched),
        row("no file", yes, None, "B", &heads, CharFileHead::Reset),
        row("no data", yes, Some(&[]), "B", &heads, CharFileHead::Reset),
        row("the header alone", yes, Some(&good[..CHAR_FILE_HEADER_SIZE]), "B", &heads, CharFileHead::Reset),
        row("not GFF", yes, Some(&magic), "B", &heads, CharFileHead::Reset),
        row("not V4.0", yes, Some(&version), "B", &heads, CharFileHead::Reset),
        row("listed", yes, Some(&good), "C", &heads, loaded(Some(2))),
        row("listed twice, its first place", yes, Some(&good), "B", &twice, loaded(Some(1))),
        row("another case", yes, Some(&good), "b", &twice, loaded(None)),
        row("not listed", yes, Some(&good), "Z", &heads, loaded(None)),
        row("no preset name", yes, Some(&good), "", &heads, loaded(None)),
        row("an empty list", yes, Some(&good), "A", &[], loaded(None)),
    ];
    for Load {
        case,
        paper,
        file,
        preset,
        list,
        head,
    } in cases
    {
        assert_eq!(
            load_head_from_char_file(paper == Is::Yes, file, preset, list),
            head,
            "{case}"
        );
    }
    assert_eq!(
        (preset_index(&heads, "B"), preset_index(&heads, "Z")),
        (Some(1), None),
        "the slider's place"
    );
}
