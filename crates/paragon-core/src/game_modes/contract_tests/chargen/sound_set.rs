//! Character creation's requirements: the voice page's pick and audition (`DragonAgeGUISystem`'s SetSoundSet 0x0060B9C0
//! and TestSoundSet 0x0060BA20 messages) on the creation screen's paper creature.

use super::*;
use crate::game_modes::chargen::sound_set_messages::{handle_message_set_sound_set, handle_message_test_sound_set};
use crate::gui::sound::SoundRequest;
use crate::world::creature::records::Voice;
use crate::world::creature::set_sound_set::{set_sound_set, sound_set};

/// When the voice page picks a set, the GUI system shall immediately give the paper creature the set as named, not as
/// its default, loading its project only for a new non-empty name. [SetSoundSet 0x0060B9C0: 0x0060BA02, 0x0060BA07;
/// ForScript_SetSoundSet 0x006BD0E0, 0x006BD173]
#[test]
fn a_picked_voice_is_given_to_the_paper_creature_not_as_its_default() {
    struct Case {
        case: &'static str,
        before: &'static str,
        name: &'static str,
        loads: Is,
    }
    const fn row(case: &'static str, before: &'static str, name: &'static str, loads: Is) -> Case {
        Case {
            case,
            before,
            name,
            loads,
        }
    }
    const CASES: [Case; 3] = [
        row("a new set", "old", "voice", Is::Yes),
        row("an empty name", "voice", "", Is::No),
        row("the set it has", "voice", "voice", Is::No),
    ];
    for Case {
        case,
        before,
        name,
        loads,
    } in CASES
    {
        let mut w = world();
        let hero = w.hero();
        set_sound_set(&mut w, hero, before, true);
        let mut paper = w.creature_data(hero).voice.clone();
        w.forget_told::<crate::gui::sound::SoundRequest>();
        assert!(
            handle_message_set_sound_set(&mut w, true, Some(&mut paper), name),
            "{case}: handled"
        );
        assert_eq!(paper.sound_set, name, "{case}");
        assert_eq!(paper.default_sound_set, before, "{case}: the default kept");
        assert_eq!(sound_set(&w, hero), before, "{case}: hero untouched");
        let loaded: Vec<(u32, String)> = if loads.yes() {
            vec![(OBJECT_INVALID, name.to_owned())]
        } else {
            vec![]
        };
        assert_eq!(crate::audio::sound_set::loads_asked(&w), loaded, "{case}");
    }
}

/// Event 48 must still commit the chosen default after a preview of the same name. Releasing
/// the preview unloads only the extra reference, leaving the hero's set for the morph rebuild.
#[test]
fn preview_then_commit_keeps_the_hero_voice_and_releases_the_preview() {
    use crate::audio::sound_set::{ProjectStep, steps_told};
    use crate::game_modes::chargen::sound_set_messages::{refresh_paper_voice, release_paper_voice};

    let mut w = world();
    let hero = w.hero();
    let mut paper = Voice::default();
    set_sound_set(&mut w, hero, "original", true);
    w.forget_told::<SoundRequest>();
    refresh_paper_voice(&mut w, &mut paper);
    assert_eq!(paper.sound_set, "original");
    assert!(handle_message_set_sound_set(&mut w, true, Some(&mut paper), "chosen"));
    assert_eq!(sound_set(&w, hero), "original");
    set_sound_set(&mut w, hero, "chosen", true);
    release_paper_voice(&mut w, &mut paper);
    assert_eq!(paper, Voice::default());
    assert_eq!(sound_set(&w, hero), "chosen");
    assert_eq!(w.creature_data(hero).voice.default_sound_set, "chosen");
    assert_eq!(
        steps_told(w.told::<SoundRequest>()),
        [
            ProjectStep::Load(OBJECT_INVALID, "original".into()),
            ProjectStep::Unload("original".into()),
            ProjectStep::Load(OBJECT_INVALID, "chosen".into()),
            ProjectStep::Unload("original".into()),
            ProjectStep::Load(hero, "chosen".into()),
            ProjectStep::Unload("chosen".into()),
        ]
    );
}

/// When the voice page auditions an entry on the creation screen's paper creature, the GUI system shall immediately ask
/// the paper creature to play that entry at probability 1, forced. [TestSoundSet 0x0060BA20: 0x0060BA56, 0x0060BA58,
/// 0x0060BA62, 0x0060BA66, 0x0060BA6D; ForScript_PlaySoundSet 0x006B5740]
#[test]
fn an_audition_plays_the_entry_on_the_paper_creature_forced() {
    let mut w = world();
    let hero = w.hero();
    let paper = Voice {
        sound_set: "preview".into(),
        ..Voice::default()
    };
    assert!(handle_message_test_sound_set(&mut w, true, Some(&paper), 7));
    assert_eq!(
        w.told::<crate::gui::sound::SoundRequest>(),
        [SoundRequest::SoundSet {
            creature: hero,
            set: "preview".into(),
            entry: 7,
            probability: 1.0,
            force: true,
        }]
    );
}

/// If the scene is not the creation screen or its paperdoll has no creature, then the GUI system shall immediately
/// leave a voice pick or an audition unhandled and change no set and play nothing. [SetSoundSet 0x0060B9C0: 0x0060B9D8,
/// 0x0060B9E2, 0x0060B9F4, 0x0060BA0C; TestSoundSet 0x0060BA20: 0x0060BA38, 0x0060BA54, 0x0060BA72]
#[test]
fn a_voice_off_the_creation_screen_or_without_its_creature_is_unhandled() {
    struct Case {
        case: &'static str,
        screen: Is,
        has_creature: Is,
    }
    const fn row(case: &'static str, screen: Is, has_creature: Is) -> Case {
        Case {
            case,
            screen,
            has_creature,
        }
    }
    const CASES: [Case; 2] = [
        row("off the creation screen", Is::No, Is::Yes),
        row("no paper creature", Is::Yes, Is::No),
    ];
    for Case {
        case,
        screen,
        has_creature,
    } in CASES
    {
        let mut w = world();
        let hero = w.hero();
        let mut creature = has_creature.yes().then(Voice::default);
        assert!(
            !handle_message_set_sound_set(&mut w, screen.yes(), creature.as_mut(), "voice"),
            "{case}: the pick"
        );
        assert!(
            !handle_message_test_sound_set(&mut w, screen.yes(), creature.as_ref(), 3),
            "{case}: the audition"
        );
        assert_eq!(sound_set(&w, hero), "", "{case}");
        assert!(
            crate::audio::sound_set::loads_asked(&w).is_empty()
                && w.told::<crate::gui::sound::SoundRequest>().is_empty(),
            "{case}"
        );
    }
}
