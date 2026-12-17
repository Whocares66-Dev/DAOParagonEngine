//! Character creation's requirements: the end of creation or of a level-up
//! (`GUICharGenBase::HandleMessage_CharGenEndMessage` 0x007FCA90): the loading mode asked for, the telemetry,
//! CHARGEN_END, the story so far, the portrait and stats, the drain and the token, in the exe's order.

use super::*;
use crate::game_modes::chargen::gui_char_gen_base::{
    CHAR_GEN_END_HERO_EXIT, CHAR_GEN_END_TELEMETRY_GROUP, CHAR_GEN_END_TELEMETRY_KIND, CHAR_GEN_END_TELEMETRY_VALUE,
    CharGenEnd, CharGenEndStep as End, handle_message_char_gen_end_message,
};
use crate::gui::levelup::CHARGEN_END;

/// The steps without the event's data, to compare orders.
fn names(steps: &[End]) -> Vec<&'static str> {
    steps
        .iter()
        .map(|s| match s {
            End::SetGameModeLoading => "loading",
            End::SendOnlineTelemetry => "telemetry",
            End::DeliverNow(_) => "event",
            End::RecordStorySoFarLevelUp => "record",
            End::UpdateCharacterPortrait => "portrait",
            End::WriteHeroStatsXml => "stats",
            End::AiMasterUpdate => "drain",
            End::ClearCharGenCreature => "clear",
        })
        .collect()
}

/// Whose end the message is.
#[derive(Clone, Copy)]
enum Who {
    /// The party's hero.
    Hero,
    /// Another creature.
    Other,
    /// The party's hero, deleted before the message.
    HeroGone,
}

/// What the world holds as the message comes, beyond the module and the hero.
#[derive(Clone, Copy, PartialEq)]
enum Given {
    /// The module deleted.
    NoModule,
    /// The app's save-game object.
    Save,
    /// The creation screen's paperdoll.
    Doll,
    /// The hero's level-up flag set.
    Flagged,
}

/// An end's case: its name, the message's mode, whose end, the exit point, what the world holds, the steps taken.
struct Case {
    case: &'static str,
    mode: i32,
    who: Who,
    exit: i32,
    given: &'static [Given],
    steps: &'static [&'static str],
}

const fn row(
    case: &'static str,
    mode: i32,
    who: Who,
    exit: i32,
    given: &'static [Given],
    steps: &'static [&'static str],
) -> Case {
    Case {
        case,
        mode,
        who,
        exit,
        given,
        steps,
    }
}

/// When creation's or a level-up's end comes, the character creation screen shall immediately take its case's steps in
/// the exe's order, from the loading mode or telemetry to the token cleared. [CharGenEnd 0x007FCA90: 0x007FCAD8,
/// 0x007FCB35, 0x007FCB53, 0x007FCB8E, 0x007FCC16, 0x007FCC29, 0x007FCC5F, 0x007FCC6D, 0x007FCC99, 0x007FCCBE,
/// 0x007FCCF4, 0x007FCD02, 0x007FCD0D, 0x007FCD26, 0x007FCD5B]
#[test]
fn an_end_takes_its_steps_in_the_exes_order() {
    use Given::*;
    use Who::*;
    const H: i32 = CHAR_GEN_END_HERO_EXIT;
    const CREATION: i32 = 0;
    const LEVEL_UP: i32 = 1;
    const MODE_2: i32 = 2;
    // The steps an end takes, named for what it does: creation's (made) and a level-up's (levelled).
    const CLEARED: &[&str] = &["clear"];
    const MADE_WHOLE: &[&str] = &["loading", "event", "record", "portrait", "stats", "drain", "clear"];
    const MADE_RECORDED: &[&str] = &["loading", "event", "record", "drain", "clear"];
    const MADE: &[&str] = &["loading", "event", "drain", "clear"];
    const LEVELLED_RECORDED: &[&str] = &["telemetry", "event", "record", "clear"];
    const LEVELLED_TOLD: &[&str] = &["telemetry", "event", "clear"];
    const LEVELLED: &[&str] = &["event", "clear"];
    #[rustfmt::skip]
    const CASES: [Case; 18] = [
        row("no module, creation", CREATION, Hero, H, &[NoModule, Save, Doll], CLEARED),
        row("no module, a level-up", LEVEL_UP, Hero, H, &[NoModule], CLEARED),
        row("creation, saved, a paperdoll", CREATION, Hero, 2, &[Save, Doll], MADE_WHOLE),
        row("creation, saved, no paperdoll", CREATION, Hero, H, &[Save], MADE_RECORDED),
        row("creation, the flag set", CREATION, Hero, H, &[Save, Flagged], MADE_RECORDED),
        row("creation of another, exit 0", CREATION, Other, 0, &[Save], MADE_RECORDED),
        row("creation, no save-game object", CREATION, Hero, 2, &[Doll], MADE),
        row("creation, no save, no paperdoll", CREATION, Hero, H, &[], MADE),
        row("creation, the hero gone", CREATION, HeroGone, 2, &[Save, Doll], MADE),
        row("the hero's level-up at exit 1", LEVEL_UP, Hero, H, &[Save, Doll], LEVELLED_RECORDED),
        row("the hero's level-up, no paperdoll", LEVEL_UP, Hero, H, &[Save], LEVELLED_RECORDED),
        row("the hero's level-up, no save", LEVEL_UP, Hero, H, &[Doll], LEVELLED_TOLD),
        row("the hero's level-up, the flag set", LEVEL_UP, Hero, H, &[Save, Doll, Flagged], LEVELLED_TOLD),
        row("the hero's level-up, the hero gone", LEVEL_UP, HeroGone, H, &[Save, Doll], LEVELLED_TOLD),
        row("the hero's level-up at exit 2", LEVEL_UP, Hero, 2, &[Save, Doll], LEVELLED),
        row("the hero's level-up at exit 0", LEVEL_UP, Hero, 0, &[], LEVELLED),
        row("another's level-up at exit 1", LEVEL_UP, Other, H, &[Save, Doll], LEVELLED),
        row("mode 2 is a level-up's", MODE_2, Hero, H, &[Save, Doll], LEVELLED_RECORDED),
    ];
    for Case {
        case,
        mode,
        who,
        exit,
        given,
        steps,
    } in CASES
    {
        let mut w = world();
        let hero = w.hero();
        if given.contains(&NoModule) {
            let m = w.module();
            w.destroy(m);
        }
        if given.contains(&Flagged) {
            w.interface_mut().can_level_up.insert(hero);
        }
        let creature = match who {
            Hero => hero,
            Other => hero + 1000,
            HeroGone => {
                w.destroy(hero);
                hero
            }
        };
        let message = CharGenEnd { creature, mode, exit };
        assert_eq!(
            names(&end_steps(
                &mut w,
                &message,
                given.contains(&Save),
                given.contains(&Doll)
            )),
            steps,
            "{case}"
        );
    }
    assert_eq!(CHAR_GEN_END_HERO_EXIT, 1, "the hero's exit point");
}

/// When an end comes, the character creation screen shall immediately deliver one CHARGEN_END (0x3B) on the module,
/// object 0 the creature, ints its mode and exit point as given, no strings. [CharGenEnd 0x007FCA90: 0x007FCBD1,
/// 0x007FCBE5, 0x007FCBF4, 0x007FCC01, 0x007FCC16]
#[test]
fn an_end_delivers_one_chargen_end_with_the_messages_words() {
    struct Case {
        case: &'static str,
        m: CharGenEnd,
    }
    const fn row(case: &'static str, m: CharGenEnd) -> Case {
        Case { case, m }
    }
    #[rustfmt::skip]
    const CASES: [Case; 3] = [
        row("creation's end", CharGenEnd { creature: 130, mode: 0, exit: 2, }),
        row("a level-up's end", CharGenEnd { creature: 77, mode: 1, exit: 1, }),
        row("words passed on unread", CharGenEnd { creature: 5, mode: 3, exit: -4, }),
    ];

    let mut w = world();
    let module = w.module();
    for Case { case, m } in CASES {
        let steps = end_steps(&mut w, &m, true, true);
        assert_eq!(
            steps.iter().filter(|s| matches!(s, End::DeliverNow(_))).count(),
            1,
            "{case}"
        );
        let e = end_event(&mut w, &m);
        assert_eq!((e.kind, e.creator, e.target), (CHARGEN_END, module, module), "{case}");
        assert_eq!(e.data.objects(), [m.creature], "{case}");
        assert_eq!(e.data.ints(), [m.mode, m.exit], "{case}");
        assert!(e.data.strings().is_empty(), "{case}");
    }
}

/// When the hero's level-up ends at exit point 1, the character creation screen shall immediately send the online
/// telemetry 'GAME' 'LAUT' with the string "0". [CharGenEnd 0x007FCA90: 0x007FCB59, 0x007FCB6E, 0x007FCB73, 0x007FCB8E]
#[test]
fn the_heros_level_up_end_sends_game_laut_0() {
    assert_eq!(CHAR_GEN_END_TELEMETRY_GROUP.to_be_bytes(), *b"GAME");
    assert_eq!(CHAR_GEN_END_TELEMETRY_KIND.to_be_bytes(), *b"LAUT");
    assert_eq!(CHAR_GEN_END_TELEMETRY_VALUE, "0");
    let mut w = world();
    let message = CharGenEnd {
        creature: w.hero(),
        mode: 1,
        exit: CHAR_GEN_END_HERO_EXIT,
    };
    assert_eq!(
        end_steps(&mut w, &message, false, false).first(),
        Some(&End::SendOnlineTelemetry)
    );
}

/// When the hero's level-up ends at exit point 1 with every point spent, the character creation screen shall record the
/// story so far: the level-up flag is read after CHARGEN_END, whose sys_chargen clears it. [CharGenEnd 0x007FCA90:
/// 0x007FCC16, 0x007FCC6D, 0x007FCCA5]
#[test]
fn the_heros_level_up_reads_its_flag_as_chargen_end_left_it() {
    let mut w = world();
    let hero = w.hero();
    w.interface_mut().can_level_up.insert(hero);
    let message = CharGenEnd {
        creature: hero,
        mode: 1,
        exit: CHAR_GEN_END_HERO_EXIT,
    };
    let mut steps = Vec::new();
    handle_message_char_gen_end_message(&mut w, &message, true, false, |w, step| {
        if matches!(step, End::DeliverNow(_)) {
            w.interface_mut().can_level_up.remove(&hero);
        }
        steps.push(step);
    });
    assert_eq!(names(&steps), ["telemetry", "event", "record", "clear"]);
}
