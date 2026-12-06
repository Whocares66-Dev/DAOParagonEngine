//! Character creation's requirements: a new game's reset as creation's first scene starts (`CharGenResetCreature`
//! 0x00738410 over `CCPlayer::ResetForCharGen` 0x0069E120), and the start menu's choice of hero (`ResetForPregame`).

use super::*;
use crate::game_modes::chargen::gui_char_gen::{ResetCreatureStep, handle_message_char_gen_reset_creature_message};
use crate::gui::views::{HeroEntry, SaveView};

/// When creation's first scene resets the creature, the player shall immediately delete the hero, the pool's members
/// and what they own, and the party, and make a new party holding a new hero alone. [CharGenResetCreature 0x00738410,
/// ResetForCharGen 0x0069E120: 0x0069E141, 0x0069E14B; DestroyParty 0x0069DDA0, 0x0069DE70; CreateParty 0x0069D200]
#[test]
fn the_reset_leaves_a_new_hero_alone_in_a_new_party() {
    struct Case {
        case: &'static str,
        hero_gone: Is,
    }
    const fn row(case: &'static str, hero_gone: Is) -> Case {
        Case { case, hero_gone }
    }
    const CASES: [Case; 2] = [
        row("a world with its hero", Is::No),
        row("a world whose hero is gone", Is::Yes),
    ];
    for Case { case, hero_gone } in CASES {
        let mut w = world();
        let (old, party) = (w.hero(), w.party());
        let follower = w.add(ObjectType::Creature, "alistair", "gen00fl_alistair", 1, Vec3::ZERO);
        set_follower_state(&mut w, follower, ACTIVE);
        let aoe = w.add(ObjectType::AreaOfEffect, "aura", "", 1, Vec3::ZERO);
        w.aoe_mut(aoe).unwrap().owner = follower;
        if hero_gone.yes() {
            w.destroy(old);
        }
        let mut laid_on = Vec::new();
        let steps = handle_message_char_gen_reset_creature_message(&mut w, |_, h| {
            laid_on.push(h);
            true
        });
        let hero = w.hero();
        assert_eq!(
            laid_on,
            [hero],
            "{case}: the default template laid over the new hero, once"
        );
        assert_ne!(hero, old, "{case}: a new creature");
        assert!(
            w.is_hero(hero) && w.get(hero).is_some_and(|h| h.kind == ObjectType::Creature),
            "{case}"
        );
        for gone in [old, follower, aoe, party] {
            assert!(w.get(gone).is_none(), "{case}: {gone} deleted");
        }
        assert_ne!(w.party(), party, "{case}: a new party");
        assert!(w.get(w.party()).is_some_and(|p| p.kind == ObjectType::Party), "{case}");
        assert_eq!(members(&w), [hero], "{case}: the new hero alone");
        assert_eq!(
            steps.last(),
            Some(&ResetCreatureStep::SetCharGenCreature(hero)),
            "{case}"
        );
    }
}

/// When creation's first scene resets the creature, the player shall immediately give the game a new party's state: an
/// empty purse, no plot flags, map zoom 1, the legend hidden, the play time 0. [ResetForCharGen 0x0069E120:
/// ResetPlayTime 0x0069D2B0 at 0x0069E124; CreateParty 0x0069D200: EnsurePlotManager 0x0062EBC0 at 0x0069D26A,
/// 0x0069D26F, 0x0069D289]
#[test]
fn the_reset_gives_a_new_partys_purse_plots_map_and_play_time() {
    let mut w = world();
    update(&mut w, 30.0);
    assert!(w.play_time() as i32 > 0, "time played before");
    let party = w.party();
    w.holdings_mut(party).unwrap().purse.money = 250;
    w.plots_mut().manager.load(&[("old_plot".to_owned(), [3, 0, 0, 0])]);
    w.interface_mut().map_zoom = 0.25;
    w.interface_mut().legend_visible = true;
    w.party_recipes_mut().push(9);
    handle_message_char_gen_reset_creature_message(&mut w, |_, _| true);
    let hero = w.hero();
    assert_eq!(w.money(hero), 0, "the purse");
    assert!(w.plots().manager.write_to_save().is_empty(), "the plot flags");
    assert_eq!(
        (w.interface().map_zoom, w.interface().legend_visible),
        (1.0, false),
        "the map"
    );
    assert_eq!(w.play_time() as i32, 0, "the play time");
    assert!(w.party_recipes().is_empty(), "the recipes");
    w.plots_mut().manager.load(&[("new_plot".to_owned(), [1, 0, 0, 0])]);
    assert_eq!(
        w.plots().manager.write_to_save(),
        [("new_plot".to_owned(), [1, 0, 0, 0])],
        "flags set after it stay"
    );
}

/// When creation's first scene resets the creature, the player shall immediately queue ENTER (8) to the module for the
/// new hero laid from the default template, and delete one it was not. [ResetForCharGen 0x0069E120 at 0x0069E161;
/// RaiseEntryEvents 0x0069DA70; CreateHero 0x0069DA38; LoadFromSavegame 0x0069DD41]
#[test]
fn the_reset_queues_the_new_heros_enter_where_its_template_was_laid() {
    struct Case {
        case: &'static str,
        laid: Is,
        left: Is,
        enter: Is,
    }
    const fn row(case: &'static str, laid: Is, left: Is, enter: Is) -> Case {
        Case {
            case,
            laid,
            left,
            enter,
        }
    }
    const CASES: [Case; 2] = [
        row("the template laid", Is::Yes, Is::Yes, Is::Yes),
        row("the template refused", Is::No, Is::No, Is::No),
    ];
    for Case {
        case,
        laid,
        left,
        enter,
    } in CASES
    {
        let mut w = world();
        w.truncate_queue(0);
        let hero = reset_for_char_gen(&mut w, |_, _| laid.yes());
        assert_eq!(w.get(hero).is_some(), left.yes(), "{case}");
        assert_eq!(w.has_queued(ENTER), enter.yes(), "{case}");
        let module = w.module();
        let from_hero = w
            .pending_events()
            .iter()
            .any(|(to, q)| *to == module && q.event.kind == ENTER && q.event.creator == hero);
        assert_eq!(from_hero, enter.yes(), "{case}: from the new hero");
    }
}

/// When creation's first scene resets the creature, the character creation screen shall immediately clear
/// CharGenCreature, refresh the paperdoll with the new hero, and publish it. [CharGenResetCreature 0x00738410:
/// 0x00738466, 0x0073848E, 0x0073849C, 0x007384BE, 0x007384C4, 0x00738510]
#[test]
fn the_reset_message_clears_the_token_then_refreshes_and_publishes_the_new_hero() {
    let mut w = world();
    let old = w.hero();
    let steps = handle_message_char_gen_reset_creature_message(&mut w, |_, _| true);
    let hero = w.hero();
    assert_ne!(hero, old, "the hero after the reset, not the one it deleted");
    assert_eq!(
        steps,
        [
            ResetCreatureStep::ClearCharGenCreature,
            ResetCreatureStep::RefreshPaperdoll(hero),
            ResetCreatureStep::SetCharGenCreature(hero),
        ]
    );
}

/// When the start menu is reset, the save proxy shall immediately choose the first hero listed, or none where the list
/// is empty. [SaveLoadProxy::ResetForPregame 0x006D0720: 0x006D077C, 0x006D07BA, 0x006D07DB, 0x006D07E9, 0x006D086F]
#[test]
fn the_start_menu_chooses_the_first_hero_listed_or_none() {
    // (case, heroes listed, hero chosen after)
    struct Case<'a> {
        case: &'a str,
        heroes: Vec<HeroEntry>,
        chosen: &'a str,
    }
    fn row<'a>(case: &'a str, heroes: Vec<HeroEntry>, chosen: &'a str) -> Case<'a> {
        Case { case, heroes, chosen }
    }

    let hero = |name: &str| HeroEntry {
        name: name.into(),
        folder: name.into(),
        ..Default::default()
    };
    let cases = [
        row("heroes listed", vec![hero("Aeducan"), hero("Surana")], "Aeducan"),
        row("an empty list", vec![], ""),
    ];
    for Case { case, heroes, chosen } in cases {
        let mut v = SaveView {
            hero: "Cousland".into(),
            heroes,
            ..Default::default()
        };
        v.reset_for_pregame();
        assert_eq!(v.hero, chosen, "{case}");
    }
}
