//! Character creation's requirements: the paperdoll's portrait (`HandleMessage_UpdatePortrait`, the portrait record and
//! its save, `SetPortraitBackground`), its figure (`CommandApplyMorph::Execute`), its voice at the listener, and the
//! head committed to the hero (`CommitHeadMorph` 0x00803000).

use super::*;
use crate::audio::voice_play::{play_voice_emitter, voice_follows_model};
use crate::game_modes::chargen::gui_paperdoll::{
    PortraitRecord, command_apply_morph_execute, commit_head_morph, handle_message_update_portrait_message,
    paper_creature_voice_at_listener, set_portrait_background,
};
use crate::world::creature::set_sound_set::sound_set;

/// A portrait with every field distinct, so a field written to the wrong place shows.
const DISTINCT: PortraitRecord = PortraitRecord {
    pitch: 1.5,
    yaw: -2.25,
    distance: 3.75,
    move_h: -0.5,
    move_v: 0.125,
    background: 6.0,
    expression: 7.0,
};

/// What a head's commit did to the hero: given its appearance again (LOD class 1) and changed (its stuck projectiles
/// gone, its default sound set taken up again; the two go together).
#[derive(Debug, PartialEq)]
struct Appearance {
    set_again: bool,
    changed: bool,
}

fn appearance(w: &World, hero: u32) -> Appearance {
    let h = w.model_state(hero).unwrap();
    let changed = crate::game::items::equipment::stuck_removals_told(w).contains(&hero);
    assert_eq!(
        changed,
        sound_set(w, hero) == "ss_default",
        "the change's two marks go together"
    );
    Appearance {
        set_again: h.lod_class == crate::rendering::model_lod_level::LOD_CLASS_LEFT,
        changed,
    }
}

/// When a portrait update comes, the paperdoll shall immediately render its creature's portrait once, and spend the
/// message unrendered where it has no creature. [HandleMessage_UpdatePortrait: 0x007BC6FF, 0x007BC74C; CCCreature::
/// UpdatePortrait 0x006AE2D0, Render at 0x006AE347]
#[test]
fn a_portrait_update_renders_once_and_is_spent_without_a_creature() {
    // (case, a message due, a creature, rendered, a second ask with a creature renders)
    let mut due = false;
    assert!(
        !handle_message_update_portrait_message(&mut due, true),
        "no message, no render"
    );
    for _ in 0..2 {
        due = true;
        assert!(
            handle_message_update_portrait_message(&mut due, true),
            "one render a message"
        );
        assert!(!due);
        assert!(!handle_message_update_portrait_message(&mut due, true), "not twice");
    }
    due = true;
    assert!(!handle_message_update_portrait_message(&mut due, false), "no creature");
    assert!(!due, "the message is spent");
    assert!(
        !handle_message_update_portrait_message(&mut due, true),
        "a creature come later is not rendered for it"
    );
}

/// When the paper creature's figure is made again, the paperdoll shall immediately hide its weapons only in the head's
/// camera mode (1). [CommandApplyMorph::Execute: CMP at 0x007C14AC, 0x007C14AF, SetModelParts3And4Flag at 0x007C14B5]
#[test]
fn the_figure_hides_its_weapons_only_in_the_heads_camera_mode() {
    struct Case {
        case: &'static str,
        mode: i32,
        hidden: Is,
    }
    const fn row(case: &'static str, mode: i32, hidden: Is) -> Case {
        Case { case, mode, hidden }
    }
    const CASES: [Case; 4] = [
        row("the head's mode", 1, Is::Yes),
        row("the whole body", 0, Is::No),
        row("past the head's", 2, Is::No),
        row("-1", -1, Is::No),
    ];
    for Case { case, mode, hidden } in CASES {
        assert_eq!(command_apply_morph_execute(mode), hidden.yes(), "{case}");
    }
}

/// When a creature speaks while the paper creature's figure is made, the paperdoll shall immediately put the paper
/// creature's voice at the listener, there to stay, and no other voice. [CommandApplyMorph::Execute 0x007C1492;
/// PlayVoice 0x00A5DBD7, SetPosition 0x00A5CD85]
#[test]
fn the_paper_creatures_voice_is_at_the_listener_and_no_other() {
    struct Case {
        case: &'static str,
        speaker: Option<u32>,
        paper: Option<u32>,
        at_listener: Is,
    }
    const fn row(case: &'static str, speaker: Option<u32>, paper: Option<u32>, at_listener: Is) -> Case {
        Case {
            case,
            speaker,
            paper,
            at_listener,
        }
    }
    const CASES: [Case; 5] = [
        row("the paper creature", Some(7), Some(7), Is::Yes),
        row("another speaker", Some(8), Some(7), Is::No),
        row("no speaker", None, Some(7), Is::No),
        row("no figure made", Some(7), None, Is::No),
        row("neither", None, None, Is::No),
    ];

    let (speaker_at, listener) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0));
    let above = Vec3::new(1.0, 2.0, 4.8);
    for Case {
        case,
        speaker,
        paper,
        at_listener,
    } in CASES
    {
        let byte = paper_creature_voice_at_listener(speaker, paper);
        assert_eq!(byte, at_listener.yes(), "{case}");
        let emitter = if at_listener.yes() { listener } else { above };
        assert_eq!(play_voice_emitter(speaker_at, byte, listener), emitter, "{case}");
        assert_eq!(voice_follows_model(byte), !at_listener.yes(), "{case}");
    }
}

/// A commit's case: its name; the paperdoll there; the head the queued commands make; the save's head field before
/// (none for no record or field); the hero handed; committed; the field after; what the hero got.
struct Commit {
    case: &'static str,
    paperdoll: bool,
    head: Option<Vec<u8>>,
    saved: Option<Vec<u8>>,
    hero_row: Option<i32>,
    committed: bool,
    saved_after: Option<Vec<u8>>,
    hero_after: Appearance,
}

/// When the head is committed, the paperdoll shall immediately run the queued commands, write the head they made over
/// the save's, and set the hero's appearance again, changed off row 0. [CommitHeadMorph 0x00803000: 0x0080304C,
/// 0x00803060..0x0080314A, 0x0080315A, 0x008031DA, 0x008031DC..0x00803229, 0x008031F3, 0x0080322B, 0x0080322E,
/// 0x0080329B, 0x008032AB; 0x006C1469, 0x006C1551, 0x006C15AA, 0x006BDFFF, 0x006BE021]
#[test]
fn a_committed_head_is_written_over_the_save_and_set_on_the_hero() {
    let none = || Appearance {
        set_again: false,
        changed: false,
    };
    #[rustfmt::skip]
    let cases = [
        Commit { case: "no paper creature", paperdoll: false, head: Some(vec![1, 2, 3]), saved: Some(vec![9, 9]), hero_row: Some(5), committed: false, saved_after: Some(vec![9, 9]), hero_after: none(), },
        Commit { case: "no head made", paperdoll: true, head: None, saved: Some(vec![9, 9]), hero_row: Some(5), committed: false, saved_after: Some(vec![9, 9]), hero_after: none(), },
        Commit { case: "over an empty field", paperdoll: true, head: Some(vec![1, 2, 3]), saved: Some(vec![]), hero_row: None, committed: true, saved_after: Some(vec![1, 2, 3]), hero_after: none(), },
        Commit { case: "over a shorter field", paperdoll: true, head: Some(vec![1, 2, 3]), saved: Some(vec![9]), hero_row: None, committed: true, saved_after: Some(vec![1, 2, 3]), hero_after: none(), },
        Commit { case: "over a longer field", paperdoll: true, head: Some(vec![1, 2, 3]), saved: Some(vec![9; 5]), hero_row: None, committed: true, saved_after: Some(vec![1, 2, 3]), hero_after: none(), },
        Commit { case: "no save field, the hero set again", paperdoll: true, head: Some(vec![1, 2, 3]), saved: None, hero_row: Some(5), committed: true, saved_after: None, hero_after: Appearance { set_again: true, changed: true, }, },
        Commit { case: "a hero at another row: changed", paperdoll: true, head: Some(vec![1]), saved: Some(vec![]), hero_row: Some(5), committed: true, saved_after: Some(vec![1]), hero_after: Appearance { set_again: true, changed: true, }, },
        Commit { case: "a hero at row 0: unchanged", paperdoll: true, head: Some(vec![1]), saved: None, hero_row: Some(0), committed: true, saved_after: None, hero_after: Appearance { set_again: true, changed: false, }, },
    ];
    for Commit {
        case,
        paperdoll,
        head,
        saved,
        hero_row,
        committed,
        saved_after,
        hero_after,
    } in cases
    {
        let (mut w, hero) = hero_at_row(hero_row.unwrap_or(5));
        let mut field = saved;
        let mut asked = false;
        let done = commit_head_morph(
            &mut crate::scripting::delivery::functions(&mut w).game,
            paperdoll,
            || {
                asked = true;
                head
            },
            field.as_mut(),
            hero_row.map(|_| hero),
        );
        assert_eq!(done, committed, "{case}");
        assert_eq!(
            asked, paperdoll,
            "{case}: the queued commands run only with a paper creature"
        );
        assert_eq!(field, saved_after, "{case}");
        assert_eq!(appearance(&w, hero), hero_after, "{case}");
        assert_eq!(
            w.model_state(hero).unwrap().appearance,
            hero_row.unwrap_or(5),
            "{case}: the row kept"
        );
        if hero_row == Some(0) {
            assert_eq!(sound_set(&w, hero), "ss_other", "{case}: the set kept");
        }
    }
}

/// When the portrait is saved to the hero, the paperdoll shall immediately write its seven values as held into the
/// save's hero record, replacing the old; with no record or fields, nothing. [SavePortraitSettings ToPlayerChar
/// 0x007FECF0: 0x007FED21, 0x007FED37, 0x007FED5A, 0x007FED92, 0x007FEDCA, 0x007FEE02, 0x007FEE3A, 0x007FEE6F,
/// 0x007FEE81, 0x007FEEB9]
#[test]
fn the_portrait_saved_writes_its_seven_values_as_held() {
    use paragon_formats::save::SavedPortrait;
    struct Case<'a> {
        case: &'a str,
        mine: PortraitRecord,
        before: PortraitRecord,
    }
    fn row<'a>(case: &'a str, mine: PortraitRecord, before: PortraitRecord) -> Case<'a> {
        Case { case, mine, before }
    }

    let wide = PortraitRecord {
        pitch: -400.0,
        yaw: 1000.0,
        distance: -3.0,
        move_h: 250.0,
        move_v: -250.0,
        background: -1.0,
        expression: 99.5,
    };

    let cases = [
        row("distinct values over zeros", DISTINCT, PortraitRecord::default()),
        row("values out of range", wide, PortraitRecord::default()),
        row("zeros over an old portrait", PortraitRecord::default(), DISTINCT),
    ];
    let fields = |r: PortraitRecord| SavedPortrait {
        pitch: Some(r.pitch),
        yaw: Some(r.yaw),
        distance: Some(r.distance),
        position_h: Some(r.move_h),
        position_v: Some(r.move_v),
        tint: Some(r.background),
        expression: Some(r.expression),
    };
    for Case { case, mine, before } in cases {
        let mut saved = fields(before);
        assert!(mine.save_portrait_settings_to_player_char(Some(&mut saved)), "{case}");
        assert_eq!(saved, fields(mine), "{case}");
    }
    let mut partial = SavedPortrait {
        distance: Some(1.0),
        ..Default::default()
    };
    assert!(DISTINCT.save_portrait_settings_to_player_char(Some(&mut partial)));
    assert_eq!(
        partial,
        SavedPortrait {
            distance: Some(DISTINCT.distance),
            ..Default::default()
        }
    );
    let mut absent: Option<SavedPortrait> = None;
    assert!(
        !DISTINCT.save_portrait_settings_to_player_char(absent.as_mut()),
        "no record"
    );
    assert_eq!(absent, None, "no fields added");
    assert_eq!(
        DISTINCT.to_list(),
        [1.5, -2.25, 3.75, -0.5, 0.125, 6.0, 7.0],
        "the seven in the file's order"
    );
    let alone = PortraitRecord {
        background: 6.0,
        ..PortraitRecord::default()
    };
    assert_eq!(
        alone.to_list(),
        [0.0, 0.0, 0.0, 0.0, 0.0, 6.0, 0.0],
        "the background is its own field alone"
    );
}

/// When the portrait's background is set, the paperdoll shall immediately write the value as given into the party's
/// hero's own record at every call, no other creature; with no hero creature, none. [SetPortraitBackground 0x007FF450:
/// 0x007FF486, GetHero 0x007FF495, GetCreatureById 0x007FF4A1, 0x007FF4A8, 0x007FF4C3, 0x007FF4D5]
#[test]
fn the_portrait_background_is_written_into_the_heros_record_as_given() {
    let mut w = world();
    let hero = w.create_hero(None);
    let other = w.add(ObjectType::Creature, "other", "other", OBJECT_INVALID, Vec3::ZERO);
    let background = |w: &World, c: u32| w.creature_data(c).portrait_background;
    assert_eq!(background(&w, hero), None, "none before");
    for value in [1.0, 4.0, 4.0, 20.0, 2.5] {
        assert!(set_portrait_background(&mut w, value));
        assert_eq!(background(&w, hero), Some(value), "{value}, the last one given");
        assert_eq!(background(&w, other), None, "{value}: another creature");
    }
    w.destroy(hero);
    assert_eq!(w.hero(), hero, "the party still names the hero's id");
    assert!(!set_portrait_background(&mut w, 6.0), "no hero creature");
    assert_eq!(background(&w, other), None);
}
