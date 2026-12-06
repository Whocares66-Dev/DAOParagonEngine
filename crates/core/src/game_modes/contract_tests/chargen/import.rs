//! Character creation's requirements: a saved hero brought into creation, whole (the import page's Import, `ImportHero`
//! 0x007386B0) or for its looks alone (a hero or save picked, `UpdateHeroAppearance` 0x00738550), both over
//! `CCPlayer::CreateHeroFromChargen` 0x0069DF10.

use super::*;
use crate::game_modes::chargen::cc_player::{IMPORT_HERO, SavedHero, create_hero_from_chargen};
use crate::game_modes::chargen::gui_char_gen::{
    ImportHeroStep, UpdateHeroAppearanceStep, handle_message_import_hero_message,
    handle_message_update_hero_appearance_message,
};

/// A save with neither of its two records missing.
const WHOLE_SAVE: SavedHero = SavedHero {
    has_hero: true,
    has_party: true,
};

/// When a whole hero is imported, the player shall immediately put the saved hero in creation's place with its party's
/// save loaded into a new party, none of the replaced party's plots or recipes kept. [CreateHeroFromChargen 0x0069DF10:
/// 0x0069DF90, 0x0069E02E, 0x0069E03B; CCParty::LoadFromSave 0x0062F320, 0x0062F378; PlotManager::Load 0x0075E300]
#[test]
fn a_whole_import_puts_the_saved_hero_in_place_with_its_partys_save() {
    let mut w = world();
    let (old, old_party) = (w.hero(), w.party());
    w.plots_mut().manager.load(&[("old_plot".to_owned(), [1, 0, 0, 0])]);
    w.party_recipes_mut().push(7);
    let mut made = OBJECT_INVALID;
    let mut loaded_into = OBJECT_INVALID;
    let done = create_hero_from_chargen(
        &mut w,
        WHOLE_SAVE,
        false,
        |_, h| {
            made = h;
            true
        },
        |w| {
            loaded_into = w.party();
            w.party_recipes_mut().push(3);
            w.plots_mut().manager.load(&[("saved_plot".to_owned(), [5, 0, 0, 0])]);
        },
    );
    assert!(done);
    assert_eq!(w.hero(), made, "the party names the hero made");
    assert_ne!(made, old);
    assert!(w.get(old).is_none(), "the old hero deleted");
    assert_ne!(loaded_into, old_party, "the save loaded into a new party");
    assert_eq!(loaded_into, w.party());
    assert_eq!(w.party_recipes(), [3]);
    assert_eq!(
        w.plots().manager.write_to_save(),
        [("saved_plot".to_owned(), [5, 0, 0, 0])]
    );
}

/// When a whole hero is imported, the player shall immediately queue to the module from the new hero, in this order,
/// ENTER (8), naming no target, and IMPORT_HERO (0x35), IMPORT_HERO only where there is a module. [CreateHeroFromChargen
/// 0x0069DF10: RaiseEntryEvents 0x0069E07C (no +0x28 written in 0x0069DA70), 0x0069E090, 0x0069E0C4, 0x0069E0D6,
/// 0x0069E0F3]
#[test]
fn a_whole_import_queues_enter_then_import_hero_to_the_module() {
    let mut w = world();
    w.truncate_queue(0);
    assert!(create_hero_from_chargen(&mut w, WHOLE_SAVE, false, |_, _| true, |_| {}));
    let (hero, module) = (w.hero(), w.module());
    let waiting: Vec<_> = w
        .pending_events()
        .into_iter()
        .map(|(to, q)| (to, q.event.kind, q.event.creator, q.event.target))
        .collect();
    assert_eq!(
        waiting,
        [
            (module, ENTER, hero, OBJECT_INVALID),
            (module, IMPORT_HERO, hero, module)
        ]
    );

    let mut w = world();
    let module = w.module();
    w.destroy(module);
    w.truncate_queue(0);
    assert!(
        create_hero_from_chargen(&mut w, WHOLE_SAVE, false, |_, _| true, |_| {}),
        "no module"
    );
    assert!(!w.has_queued(IMPORT_HERO), "no module, no IMPORT_HERO");
}

/// While the world is held, the player shall never deliver a whole import's ENTER and IMPORT_HERO; once it runs again
/// they are due, behind the events queued before them. [CreateHeroFromChargen 0x0069DF10: AddEventDeltaTime(0, 0, ..)
/// at 0x0069E0F3]
#[test]
fn a_whole_imports_events_wait_while_the_world_is_held_behind_those_before() {
    let mut w = world();
    w.truncate_queue(0);
    let module = w.module();
    let at = w.world_ms();
    let mut earlier = EventData::new(1);
    earlier.target = module;
    w.queue(crate::scripting::events::Queued {
        at,
        event: earlier,
        script: None,
    });
    w.set_held(true);
    assert!(create_hero_from_chargen(&mut w, WHOLE_SAVE, false, |_, _| true, |_| {}));
    assert!(w.pending_events().iter().all(|(_, q)| q.at == at), "due now");
    assert!(w.next_given_to().is_none(), "none delivered while held");
    w.set_held(false);
    let order: Vec<i32> = std::iter::from_fn(|| w.next_given_to().map(|(_, q)| q.event.kind)).collect();
    assert_eq!(order, [1, ENTER, IMPORT_HERO]);
}

/// When a hero's looks alone are imported, the player shall immediately put the saved hero in creation's place and
/// never load its party's save or queue ENTER or IMPORT_HERO. [CreateHeroFromChargen 0x0069DF10: 0x0069E02E,
/// 0x0069E073]
#[test]
fn the_looks_alone_replace_the_hero_and_load_and_tell_nothing() {
    let mut w = world();
    w.truncate_queue(0);
    let old = w.hero();
    let mut party_loaded = false;
    assert!(create_hero_from_chargen(
        &mut w,
        WHOLE_SAVE,
        true,
        |_, _| true,
        |_| party_loaded = true
    ));
    assert_ne!(w.hero(), old);
    assert!(!party_loaded);
    assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER));
}

/// If the save lacks the hero's record or the party's, then the player shall immediately answer that the import failed
/// and change nothing: no hero made, the old hero and party kept. [CreateHeroFromChargen 0x0069DF10: 0x0069DF57,
/// 0x0069DF70; CCParty::LoadFromSave 0x0062F32E]
#[test]
fn a_save_without_its_records_imports_nothing() {
    struct Case {
        case: &'static str,
        saved: SavedHero,
    }
    const fn row(case: &'static str, saved: SavedHero) -> Case {
        Case { case, saved }
    }
    #[rustfmt::skip]
    const CASES: [Case; 2] = [
        row("no hero record", SavedHero { has_hero: false, has_party: true, }),
        row("no party record", SavedHero { has_hero: true, has_party: false, }),
    ];
    for Case { case, saved } in CASES {
        for appearance_only in [false, true] {
            let mut w = world();
            let (old, party) = (w.hero(), w.party());
            let (mut asked, mut party_loaded) = (false, false);
            let done = create_hero_from_chargen(
                &mut w,
                SavedHero { ..saved },
                appearance_only,
                |_, _| {
                    asked = true;
                    true
                },
                |_| party_loaded = true,
            );
            assert!(!done, "{case}");
            assert!(!asked && !party_loaded, "{case}: no hero made, no party loaded");
            assert_eq!((w.hero(), w.party()), (old, party), "{case}");
            assert!(w.get(old).is_some() && w.get(party).is_some(), "{case}");
            assert!(!w.has_queued(IMPORT_HERO), "{case}");
        }
    }
}

/// If the hero cannot be made from its record, or the party no longer names it once its save is loaded, then the player
/// shall immediately answer that the import failed and queue neither ENTER nor IMPORT_HERO. [CreateHeroFromChargen
/// 0x0069DF10: 0x0069E023, 0x0069E057, 0x0069E060, 0x0069E066]
#[test]
fn a_hero_not_made_or_lost_fails_the_import_without_events() {
    struct Case {
        case: &'static str,
        laid: Is,
        lost: Is,
        loads: Is,
    }
    const fn row(case: &'static str, laid: Is, lost: Is, loads: Is) -> Case {
        Case {
            case,
            laid,
            lost,
            loads,
        }
    }
    const CASES: [Case; 2] = [
        row("the record refused", Is::No, Is::No, Is::No),
        row("the hero lost in the party's load", Is::Yes, Is::Yes, Is::Yes),
    ];
    for Case {
        case,
        laid,
        lost,
        loads,
    } in CASES
    {
        let mut w = world();
        w.truncate_queue(0);
        let mut party_loaded = false;
        let done = create_hero_from_chargen(
            &mut w,
            WHOLE_SAVE,
            false,
            |_, _| laid.yes(),
            |w| {
                party_loaded = true;
                if lost.yes() {
                    let h = w.hero();
                    w.destroy(h);
                }
            },
        );
        assert!(!done, "{case}");
        assert_eq!(party_loaded, loads.yes(), "{case}");
        assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER), "{case}");
    }
}

/// When the record leaves the imported hero out of the party, the player shall immediately make it an ACTIVE member
/// with player_core its script; a hero the record makes a member keeps its own script. [CreateHeroFromChargen
/// 0x0069DF10: 0x0069DFC1, 0x0069DFC8, 0x0069DFCE, 0x0069DFEB, 0x0069E015]
#[test]
fn a_hero_the_record_leaves_out_joins_as_player_core() {
    struct Case {
        case: &'static str,
        state: i32,
        script: &'static str,
    }
    const fn row(case: &'static str, state: i32, script: &'static str) -> Case {
        Case { case, state, script }
    }
    const CASES: [Case; 2] = [
        row("left out of the party", AVAILABLE, "player_core"),
        row("made a member", ACTIVE, "other"),
    ];
    for Case { case, state, script } in CASES {
        let mut w = world();
        let done = create_hero_from_chargen(
            &mut w,
            WHOLE_SAVE,
            true,
            |w, h| {
                set_follower_state(w, h, state);
                w.script_state_mut(h).unwrap().script = "other".into();
                true
            },
            |_| {},
        );
        assert!(done, "{case}");
        let hero = w.hero();
        assert_eq!(members(&w), [hero], "{case}");
        assert_eq!(w.script_state(hero).unwrap().script, script, "{case}");
    }
}

/// When the import page's Import comes, the character creation screen shall immediately clear CharGenCreature, import
/// the whole hero, and give the paperdoll and the token the hero imported. [ImportHero 0x007386B0: 0x00738717,
/// 0x00738740, 0x00738744, 0x00738763, 0x0073877E, 0x00738785, 0x007387B0, 0x0073883D]
#[test]
fn the_import_message_clears_the_token_imports_then_refreshes_and_registers() {
    struct Case {
        case: &'static str,
        paperdoll: Is,
    }
    const fn row(case: &'static str, paperdoll: Is) -> Case {
        Case { case, paperdoll }
    }
    const CASES: [Case; 2] = [row("with a paperdoll", Is::Yes), row("without a paperdoll", Is::No)];
    for Case { case, paperdoll } in CASES {
        let mut w = world();
        let old = w.hero();
        let mut party_loaded = false;
        let import = handle_message_import_hero_message(&mut w, paperdoll.yes(), |w| {
            create_hero_from_chargen(w, WHOLE_SAVE, false, |_, _| true, |_| party_loaded = true)
        });
        let hero = w.hero();
        assert_ne!(hero, old, "{case}");
        assert!(import.handled, "{case}");
        assert!(party_loaded && w.has_queued(IMPORT_HERO), "{case}: a whole import");
        let mut steps = vec![ImportHeroStep::ClearCharGenCreature];
        if paperdoll.yes() {
            steps.push(ImportHeroStep::RefreshPaperdoll(hero));
        }
        steps.push(ImportHeroStep::SetCharGenCreature(hero));
        assert_eq!(import.steps, steps, "{case}");
    }
}

/// When the import page picks a hero or save, the character creation screen shall immediately clear CharGenCreature,
/// import its looks alone, and give the paperdoll and token the hero. [UpdateHeroAppearance 0x00738550: 0x007385A6,
/// 0x007385DA, 0x007385DE, 0x0073860B, 0x00738624, 0x00738670, 0x00738697]
#[test]
fn the_pick_message_clears_the_token_imports_the_looks_then_refreshes_and_publishes() {
    for word in [0, 1, 2] {
        let mut w = world();
        w.truncate_queue(0);
        let old = w.hero();
        let update = handle_message_update_hero_appearance_message(&mut w, word, |w, _| {
            create_hero_from_chargen(w, WHOLE_SAVE, true, |_, _| true, |_| {})
        });
        let hero = w.hero();
        assert_ne!(hero, old, "third word {word}");
        assert!(w.get(old).is_none(), "third word {word}");
        assert!(update.handled, "third word {word}");
        assert_eq!(
            update.steps,
            [
                UpdateHeroAppearanceStep::ClearCharGenCreature,
                UpdateHeroAppearanceStep::RefreshPaperdoll(hero),
                UpdateHeroAppearanceStep::SetCharGenCreature(hero),
            ],
            "third word {word}"
        );
        assert!(
            !w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER),
            "the looks alone tell the module nothing"
        );
    }
}

/// When the import page picks a hero or a save, the character creation screen shall immediately ask the import to list
/// the saves again only where the message's third word is exactly 1. [UpdateHeroAppearance 0x00738550: 0x007385C0]
#[test]
fn the_pick_lists_the_saves_again_only_for_a_third_word_of_1() {
    struct Case {
        case: &'static str,
        word: i32,
        refresh: Is,
    }
    const fn row(case: &'static str, word: i32, refresh: Is) -> Case {
        Case { case, word, refresh }
    }
    const CASES: [Case; 4] = [
        row("1", 1, Is::Yes),
        row("0", 0, Is::No),
        row("2", 2, Is::No),
        row("-1", -1, Is::No),
    ];
    for Case { case, word, refresh } in CASES {
        let mut w = world();
        let mut asked = None;
        handle_message_update_hero_appearance_message(&mut w, word, |_, r| {
            asked = Some(r);
            true
        });
        assert_eq!(asked, Some(refresh.yes()), "third word {case}");
    }
}

/// If a hero's import fails, then the character creation screen shall immediately answer the message unhandled,
/// CharGenCreature left cleared and the old hero kept. [ImportHero 0x007386B0: 0x0073874B; UpdateHeroAppearance
/// 0x00738550: 0x007385E5; CreateHeroFromChargen 0x0069DF70]
#[test]
fn a_failed_import_leaves_the_message_unhandled_and_the_token_cleared() {
    const NO_PARTY: SavedHero = SavedHero {
        has_hero: true,
        has_party: false,
    };
    for (case, saved) in [
        ("a save without the party's record", NO_PARTY),
        ("a refused import", WHOLE_SAVE),
    ] {
        let refused = case == "a refused import";
        let mut w = world();
        let old = w.hero();
        let import = handle_message_import_hero_message(&mut w, true, |w| {
            !refused && create_hero_from_chargen(w, SavedHero { ..saved }, false, |_, _| true, |_| {})
        });
        assert!(!import.handled, "Import, {case}");
        assert_eq!(import.steps, [ImportHeroStep::ClearCharGenCreature], "Import, {case}");
        assert_eq!(w.hero(), old, "Import, {case}");

        let mut w = world();
        let old = w.hero();
        let update = handle_message_update_hero_appearance_message(&mut w, 1, |w, _| {
            !refused && create_hero_from_chargen(w, SavedHero { ..saved }, true, |_, _| true, |_| {})
        });
        assert!(!update.handled, "a pick, {case}");
        assert_eq!(
            update.steps,
            [UpdateHeroAppearanceStep::ClearCharGenCreature],
            "a pick, {case}"
        );
        assert_eq!(w.hero(), old, "a pick, {case}");
    }
}
