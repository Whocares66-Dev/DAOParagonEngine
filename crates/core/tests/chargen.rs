//! Contracts of a new game's reset and of the hero's import in character creation, through core's public API alone.
//!
//! Each test is named for the exe function it pins and cites the instruction that sets the rule. The creation screen's
//! messages (`CharGenResetCreature` 0x00738410, `UpdateHeroAppearance` 0x00738550, `ImportHero` 0x007386B0) hold no rule of
//! their own: what they do is what the core functions they call do, pinned here at the handler's call.

mod common;

use paragon_core::chargen::{IMPORT_HERO, SavedHero, create_hero_from_chargen, reset_for_char_gen};
use paragon_core::script_commands::{GET_BACKGROUND_DEFAULTS_INDEX, START_CHAR_GEN};
use paragon_core::views::{HeroEntry, SaveEntry, SaveView};
use paragon_core::{ObjectType, World, party_members, restore_follower_state};

/// `FOLLOWER_STATE_AVAILABLE` (script.ldf): in the pool, not in the active party.
const AVAILABLE: i32 = 2;
/// script.ldf's `EVENT_TYPE_ENTER`, which a hero's entry raises to the module.
const ENTER: i32 = 8;

fn saved() -> SavedHero {
    SavedHero {
        has_hero: true,
        has_party: true,
    }
}

/// `ResetPlayTime` (0x0069D2B0, whose store is at 0x0069D2B3; the call at 0x0069E124 in `ResetForCharGen`): a new game or character creation starts
/// counting play time from 0, whatever was played before.
#[test]
fn reset_play_time_0x0069d2b0_starts_a_new_game_at_zero() {
    let mut w = World::default();
    w.tick(90.0);
    assert!(w.play_time() >= 90.0, "the time played counts");
    reset_for_char_gen(&mut w, |_, _| {});
    assert_eq!(w.play_time() as i32, 0);
}

/// `CCPlayer::ResetForCharGen` (0x0069E120), which `CharGenResetCreature` (0x00738410) runs at 0x0073848E as creation's
/// first scene starts: only a fresh hero, a new party and zero play time are left. The old hero (0x0069E141 not taken),
/// the pool's followers with what they own (`DestroyParty` 0x0069DDA0, 0x0069DE70), the party object and its money and
/// plots are gone; the map's settings are a new party's (`CreateParty` 0x0069D200); the new hero is the one the world
/// calls the hero, alone in the party, and its ENTER is queued to the module (`RaiseEntryEvents` 0x0069DA70).
#[test]
fn reset_for_chargen_0x0069e120_leaves_only_a_fresh_hero() {
    let mut w = World::default();
    w.tick(30.0);
    let old = w.hero();
    let follower = w.add(ObjectType::Creature, "alistair", "gen00fl_alistair", 1, [0.0; 3]);
    restore_follower_state(&mut w, follower, 1);
    let aoe = w.add(ObjectType::AreaOfEffect, "aura", "", 1, [0.0; 3]);
    w.get_mut(aoe).unwrap().aoe.as_mut().unwrap().owner = follower;
    let party = w.party();
    w.get_mut(party).unwrap().state.insert("money", 250);
    w.restore_plot("plot", [1, 0, 0, 0]);
    w.map_zoom = 0.5;
    w.legend_visible = true;

    let mut laid_on = None;
    let hero = reset_for_char_gen(&mut w, |_, h| laid_on = Some(h));

    assert_eq!(laid_on, Some(hero), "the new hero's template is laid over it");
    assert_eq!(w.hero(), hero);
    assert_ne!(hero, old, "a new creature, not the old one kept");
    for gone in [old, follower, aoe, party] {
        assert!(w.get(gone).is_none(), "{gone} is deleted");
    }
    assert!(w.is_hero(hero));
    assert_eq!(w.money(hero), 0, "a new party's purse");
    assert!(w.plots_stored().is_empty(), "a new party's plot manager");
    assert_eq!((w.map_zoom, w.legend_visible), (1.0, false), "CreateParty 0x0069D200");
    assert_eq!(party_members(&w), [hero]);
    assert_eq!(w.play_time() as i32, 0);
    assert!(w.has_queued(ENTER));
}

/// `ResetForCharGen` with no hero to delete (0x0069E141 taken) still makes the party and the hero afresh.
#[test]
fn reset_for_chargen_0x0069e141_without_a_hero_still_makes_one() {
    let mut w = World::default();
    let old = w.hero();
    w.destroy(old);
    let hero = reset_for_char_gen(&mut w, |_, _| {});
    assert!(w.get(hero).is_some() && w.is_hero(hero));
}

/// `CharGenResetCreature` (0x00738410, the call at 0x0073848E): what the message does is the reset, so a creation screen
/// opened twice leaves the same one hero, not two.
#[test]
fn char_gen_reset_creature_0x00738410_twice_leaves_one_hero() {
    let mut w = World::default();
    let first = reset_for_char_gen(&mut w, |_, _| {});
    let second = reset_for_char_gen(&mut w, |_, _| {});
    assert!(w.get(first).is_none(), "the first reset's hero is replaced");
    assert_eq!(w.hero(), second);
    assert_eq!(party_members(&w), [second]);
}

/// `CCPlayer::CreateHeroFromChargen` (0x0069DF10) for a whole import (0x0069E02E not taken), which `ImportHero`
/// (0x007386B0, the call at 0x00738744) makes: the saved hero takes creation's place with its party's save loaded, and the
/// module is told, ENTER and IMPORT_HERO from the new hero (0x0069E0F3).
#[test]
fn import_hero_0x007386b0_replaces_the_hero_and_tells_the_module() {
    let mut w = World::default();
    let old = w.hero();
    let mut party_loaded = false;
    let made = create_hero_from_chargen(&mut w, saved(), false, |_, _| true, |_| party_loaded = true);
    assert!(made);
    assert_ne!(w.hero(), old);
    assert!(w.get(old).is_none());
    assert!(party_loaded, "CCParty::LoadFromSave 0x0062F320");
    assert!(w.has_queued(IMPORT_HERO) && w.has_queued(ENTER));
}

/// `UpdateHeroAppearance` (0x00738550, the call at 0x007385DE): the looks alone (0x0069E073 taken) replace the hero but
/// load no party and tell the module nothing.
#[test]
fn update_hero_appearance_0x00738550_takes_the_looks_alone() {
    let mut w = World::default();
    let old = w.hero();
    let mut party_loaded = false;
    assert!(create_hero_from_chargen(
        &mut w,
        saved(),
        true,
        |_, _| true,
        |_| party_loaded = true
    ));
    assert_ne!(w.hero(), old);
    assert!(!party_loaded);
    assert!(!w.has_queued(IMPORT_HERO) && !w.has_queued(ENTER));
}

/// `CreateHeroFromChargen` (0x0069DF10): a save without the hero's record or the party's (0x0069DF57, 0x0069DF70) changes
/// nothing; a hero whose record cannot be laid over fails the import (0x0069E060) and the module hears nothing.
#[test]
fn create_hero_from_chargen_0x0069df57_without_its_records_or_its_hero_fails() {
    let mut w = World::default();
    let old = w.hero();
    let no_party = SavedHero {
        has_hero: true,
        has_party: false,
    };
    assert!(!create_hero_from_chargen(&mut w, no_party, false, |_, _| true, |_| {}));
    assert_eq!(w.hero(), old, "nothing deleted");
    assert!(!create_hero_from_chargen(&mut w, saved(), false, |_, _| false, |_| {}));
    assert!(!w.has_queued(IMPORT_HERO));
}

/// `CreateHeroFromChargen` (0x0069DF10): a record that leaves the hero out of the party (0x0069DFC8 not taken) has it joined
/// as the player, ACTIVE (0x0069E015) with player_core its script (0x0069DFCE).
#[test]
fn create_hero_from_chargen_0x0069e015_joins_a_hero_the_record_leaves_out() {
    let mut w = World::default();
    let made = create_hero_from_chargen(
        &mut w,
        saved(),
        true,
        |w, hero| {
            restore_follower_state(w, hero, AVAILABLE);
            w.get_mut(hero).unwrap().script = "other".into();
            true
        },
        |_| {},
    );
    assert!(made);
    let hero = w.hero();
    assert_eq!(party_members(&w), [hero]);
    assert_eq!(w.get(hero).unwrap().script, "player_core");
}

/// `SaveLoadProxy::ResetForPregame` (0x006D0720): the start menu empties the chosen hero (0x006D077C, 0x006D07BA) and takes
/// the list's first (0x006D086F); with no hero listed (0x006D07DB, 0x006D07E9 taken) the choice stays empty, where
/// `ChooseHero` would leave the one chosen before.
#[test]
fn reset_for_pregame_0x006d0720_empties_the_choice_then_takes_the_first_hero() {
    let hero = |name: &str| HeroEntry {
        name: name.into(),
        folder: name.into(),
        ..Default::default()
    };
    let mut v = SaveView {
        hero: "Cousland".into(),
        heroes: vec![hero("Aeducan"), hero("Surana")],
        ..Default::default()
    };
    v.reset_for_pregame();
    assert_eq!(v.hero, "Aeducan");
    v.heroes.clear();
    v.reset_for_pregame();
    assert_eq!(v.hero, "", "an empty list leaves no hero chosen");
}

/// `SaveLoadProxy::ImportHeroFromSave` (0x006D1850; its import at 0x006D19E4): the hero chosen becomes the current one
/// (0x006D1891 and 0x006D18DE not taken; an index past the list, taken, leaves it); its saves are listed again when asked
/// (0x006D190A); an empty save list (0x006D1925, 0x006D192F) or an index past it (0x006D194E) loads nothing; a failed load
/// or import answers false (0x006D19C5, 0x006D19D0, 0x006D19EB), a done one makes the folder it answers the current hero
/// (0x006D1A2C).
#[test]
fn import_hero_from_save_0x006d1850_takes_the_chosen_hero_and_save() {
    let hero = |name: &str| HeroEntry {
        name: name.into(),
        folder: name.into(),
        ..Default::default()
    };
    let mut v = SaveView {
        heroes: vec![hero("Aeducan"), hero("Surana")],
        ..Default::default()
    };
    assert!(!v.import_hero_from_save(0, 0, false, |_| {}, |_| unreachable!("no saves listed")));
    assert_eq!(v.hero, "Aeducan");
    assert!(!v.import_hero_from_save(5, 0, false, |_| {}, |_| unreachable!("no saves listed")));
    assert_eq!(v.hero, "Aeducan", "an index past the hero list leaves the current hero");

    let mut listed = false;
    let found = v.import_hero_from_save(
        1,
        0,
        true,
        |v| {
            listed = true;
            v.files = vec![SaveEntry {
                load: format!("{}/Slot_1", v.hero),
                ..Default::default()
            }];
        },
        |_| None,
    );
    assert!(listed, "the hero's saves are listed again when asked");
    assert!(!found, "the import failed");
    assert_eq!(v.hero, "Surana", "the chosen hero is current even so");

    assert!(
        !v.import_hero_from_save(1, 3, false, |_| {}, |_| unreachable!("no save 3")),
        "an index past the saves loads nothing"
    );
    let mut asked = None;
    assert!(v.import_hero_from_save(
        1,
        0,
        false,
        |_| {},
        |e| {
            asked = Some(e.load.clone());
            Some("Surana_1".into())
        }
    ));
    assert_eq!(asked.as_deref(), Some("Surana/Slot_1"));
    assert_eq!(
        v.hero, "Surana_1",
        "the folder the import answers becomes the current hero"
    );
}

/// GUIPaperdoll::GetNoseShapeCount 0x007FE610: the Nose slider runs to 6, 4, 6, 6, 5, 6 shapes for the race and gender
/// indexes 0 to 5 (the jump table at 0x007FE61A), and an index past 5 has none (0x007FE633), as the shape lists are long.
#[test]
fn get_nose_shape_count_by_race_and_gender() {
    use paragon_core::panels::appearance::{NOSE_SHAPES, get_nose_shape_count};
    let counts: Vec<usize> = (0..=6).map(get_nose_shape_count).collect();
    assert_eq!(counts, [6, 4, 6, 6, 5, 6, 0]);
    for (index, shapes) in NOSE_SHAPES.iter().enumerate() {
        assert_eq!(get_nose_shape_count(index as u8), shapes.len());
    }
}

/// `StartCharGen` (0x0066B0E0, command 746): no creature of that id, nothing is asked for (`0066b1bd`).
#[test]
fn start_char_gen_0x0066b0e0_does_nothing_for_no_creature() {
    use common::{call, world};
    use paragon_core::OBJECT_INVALID;
    use paragon_core::Value::{Int as I, Object as O};
    let (mut w, _) = world();
    let hero = w.hero();
    call(&mut w, hero, START_CHAR_GEN, &[O(OBJECT_INVALID), I(0), I(1)]);
    assert_eq!(w.interface.start_chargen, None);
    call(&mut w, hero, START_CHAR_GEN, &[O(hero), I(0), I(1)]);
    assert_eq!(w.interface.start_chargen, Some((hero, 0)));
}

/// `GetBackgroundDefaultsIndex` (0x0066C500, command 637): a creature without stats (no properties) gives -1 (`0066c548`).
#[test]
fn background_defaults_index_0x0066c500_is_minus_one_without_stats() {
    use common::{call, creature, world};
    use paragon_core::Value::{Int as I, Object as O};
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    assert_eq!(call(&mut w, hero, GET_BACKGROUND_DEFAULTS_INDEX, &[O(c)]), [I(-1)]);
}
