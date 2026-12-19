//! The party's requirements: membership, the pool (+0x244), the active party (+0x234), the follower records (+0x2A8),
//! the non-party followers (+0x260) and the leader (+0x1E8), all changed through `SetFollowerState` (0x0063B9A0) and
//! its four steps (`AddToPool` 0x0063A020, `Add` 0x00637560, `Remove` 0x006377E0, `RemoveFromPartyPool` 0x0063B8B0).

use super::*;
use crate::ai::tactics::party_tactics::PartyTactics;
use crate::game::party::membership::{
    collect_active_party_members, for_script_set_party_leader, get_party, in_party, is_active_party_member,
    is_non_party_follower, load_from_struct_active, set_leader,
};
use crate::game::party::tests_support::{hero_a_b, hero_and_follower, non_party_followers};
use crate::gui::interface_queues::level_up_notices_told;
use crate::rendering::model_lod_level::{LOD_CLASS_CONSTRUCTED, LOD_CLASS_LEFT, LOD_CLASS_PARTY};
use crate::scripting::commands::names::{ADD_NON_PARTY_FOLLOWER, ADD_TO_PARTY, GET_NUM_TACTICS, REMOVE_FROM_PARTY};

/// Fixture: a group id that is not the party's (`PARTY_GROUP`, 0).
const OTHER_GROUP: i32 = 3;

/// Fixture: Survival's second rank (abilities 100051 to 100054, `perception::refresh_survival`).
const SURVIVAL_RANK_2: i32 = 100_052;

/// Fixture: the first heroic property, id 1000 (HeroicStats row 0, `LoadHeroicDefinitions` 0x007966D0).
const HEROIC: i32 = 1000;

/// The tags of `ids`, the hero named "hero": a list read as names.
fn tags(w: &World, ids: &[u32]) -> Vec<String> {
    ids.iter()
        .map(|&o| {
            if o == w.hero() {
                "hero".to_string()
            } else {
                w.get(o).map_or("?".into(), |c| c.tag.clone())
            }
        })
        .collect()
}

/// The active party and the pool.
fn lists(w: &World) -> (Vec<u32>, Vec<u32>) {
    (members(w), pool(w))
}

/// The active party read as names.
fn order(w: &World) -> Vec<String> {
    tags(w, &members(w))
}

fn lod(w: &World, o: u32) -> i32 {
    w.model_state(o).unwrap().lod_class
}

/// A world whose active party is `f` alone: the hero made UNAVAILABLE (kept in the pool).
fn sole_follower() -> (World, u32, u32) {
    let (mut w, hero, f) = hero_and_follower();
    set_follower_state(&mut w, hero, UNAVAILABLE);
    assert_eq!(members(&w), [f]);
    (w, hero, f)
}

/// Tactics unlike a new object's, as a save would give them: three rows of their own, a preset chosen and edited, AI
/// off.
fn used_tactics() -> crate::ai::tactics::saved::TacticsRecord {
    use crate::ai::tactics::saved::{TacticRowRecord, TacticsRecord};
    let row = |command| TacticRowRecord {
        command,
        command_param: command * 10,
        ..TacticRowRecord::default()
    };
    let rows = vec![row(5), row(6), row(7)];
    TacticsRecord {
        party_ai: false,
        edited: true,
        preset_kind: 2,
        preset_index: 1,
        rows: rows.clone(),
        preset_ids: vec![10, 20],
        custom_slots: vec![rows; 3],
    }
}

/// A creature's tactics as a save would write them, none where it has none.
fn tactics_of(w: &World, o: u32) -> Option<crate::ai::tactics::saved::TacticsRecord> {
    PartyTactics::of(w, o).map(PartyTactics::record)
}

// Joining.

/// When a creature outside the pool is given state 1 or 7, the party shall immediately append it to the pool with a new
/// record of that state, new tactics, new party data and the party's inventory. [SetFollowerState 0x0063B9A0, AddToPool
/// 0x0063A020, EnsurePartyTactics 0x006A9030, JoinPartyInventory 0x006A8C10, EnsurePartyData 0x0071CCD0,
/// GuiAbilitiesAddIfNotOwner 0x00719B30, ScriptCommand::ADDTOPARTY 0x0065E560]
#[test]
fn a_creature_joining_the_pool_gets_a_record_tactics_and_the_partys_inventory() {
    // (case, how it joins, the state it is given)
    #[rustfmt::skip]
    let cases: [(&str, Option<i32>, i32, FollowerState); 3] = [
        ("ACTIVE", Some(ACTIVE), ACTIVE, FollowerState::Active),
        ("LOCKED_ACTIVE", Some(LOCKED_ACTIVE), LOCKED_ACTIVE, FollowerState::LockedActive),
        ("AddToParty", None, ACTIVE, FollowerState::Active),
    ];
    for (case, number, state, held) in cases {
        let (mut w, hero) = hero_alone();
        crate::test_support::install_item_ability_types(&mut w);
        let party = w.party();
        w.set_money(party, 10);
        let potion = w.add(ObjectType::Item, "potion", "potion", w.module(), Vec3::ZERO);
        let instance = crate::game::party::item_abilities::ItemInstance {
            ability: 5,
            tag: "potion".into(),
            item: potion,
        };
        w.party_state_mut().item_abilities.insert(hero, vec![instance]);
        let a = follower(&mut w, "a", AVAILABLE);
        let c = stranger(&mut w, "c");
        w.holdings_mut(c).unwrap().purse.money = 50;
        assert!(!w.interface().quickbars.contains_key(&c));
        match number {
            Some(n) => set_state(&mut w, c, n),
            None => {
                call(&mut w, hero, ADD_TO_PARTY, &[O(c), O(hero)]);
            }
        }
        assert_eq!(pool(&w), [hero, a, c], "{case}: appended");
        assert_eq!(record(&w, c).copied(), Some(FollowerInfo::new(held)), "{case}");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, c), state, "{case}");
        assert_eq!(
            PartyTactics::of(&w, c),
            Some(&PartyTactics::default()),
            "{case}: new tactics"
        );
        assert_eq!(w.pack_of(c), party, "{case}: the party's inventory");
        assert_eq!(w.money(party), 60, "{case}: its money the party's");
        assert_eq!(w.holdings(c).unwrap().purse.money, 0, "{case}");
        assert!(w.interface().quickbars.contains_key(&c), "{case}: party data");
        let held = w.party_state().item_abilities.get(&c).cloned().unwrap_or_default();
        assert!(
            held.iter().any(|i| i.ability == 5 && i.item == potion),
            "{case}: {held:?}"
        );
    }
}

/// When a creature joins the active party, the party shall immediately list it, put it in group 0, make it active at a
/// member's AI level and level-of-detail class, and count it in the survival tracking. [Add 0x00637560: 0x006375DB,
/// 0x00637753, 0x00637760, 0x0063777C, 0x00637786, 0x006377AD; IsInParty 0x00631830]
#[test]
fn a_creature_joining_the_active_party_takes_the_partys_group_and_is_made_active() {
    for (case, number) in [("ACTIVE", ACTIVE), ("LOCKED_ACTIVE", LOCKED_ACTIVE)] {
        let (mut w, hero) = hero_alone();
        let c = stranger(&mut w, "c");
        w.standing_mut(c).unwrap().allegiance.group = OTHER_GROUP;
        w.abilities_mut(c)
            .unwrap()
            .give(crate::game::abilities::held::AbilityType::Skill, SURVIVAL_RANK_2);
        crate::test_support::set_health(&mut w, c, 5.0);
        crate::world::state::object::set_object_active(&mut w, c, false);
        assert_eq!(lod(&w, c), LOD_CLASS_CONSTRUCTED);
        assert_eq!(w.tracking().survival.rank, 0);
        let icon = |w: &World| crate::gui::floaty_stats::plot_icon(true, true, in_party(w, c), true, false);
        assert_eq!(icon(&w), "PlotDestination");
        w.forget_band_pass();
        set_state(&mut w, c, number);
        assert_eq!(members(&w), [hero, c], "{case}");
        assert_eq!(ask(&mut w, GET_GROUP_ID, c), 0, "{case}");
        assert!(w.activity(c).unwrap().is_active(), "{case}");
        assert_eq!(ai_level(&w, c), AI_MEMBER, "{case}");
        assert_eq!(lod(&w, c), LOD_CLASS_PARTY, "{case}");
        assert!(w.band_pass_asked(), "{case}");
        assert_eq!(w.tracking().survival.rank, 2, "{case}");
        assert_eq!(icon(&w), "", "{case}");
        assert_eq!(ask(&mut w, IS_FOLLOWER, c), 1, "{case}");
        assert_eq!(selection(&w), [hero], "{case}");
    }
}

/// When a pool member is given state 1, 2, 3, 5 or 7, the party shall immediately rewrite its record's state alone, the
/// rest of its record, its place, tactics and party data kept. [AddToPool 0x0063A020: 0x0063A194..0x0063A1A8;
/// EnsurePartyData 0x0071CD0C]
#[test]
fn a_pool_member_given_another_state_keeps_the_rest_of_its_record() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", AVAILABLE);
    let b = follower(&mut w, "b", AVAILABLE);
    call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(a), I(4)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(a), I(1)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(a), I(0)]);
    PartyTactics::of_mut(&mut w, a).unwrap().set_row_count(9);
    w.interface_mut().quickbars.get_mut(&a).unwrap().current = 3;
    // (case, the number given, the state then held)
    let cases = [
        ("ACTIVE", ACTIVE, FollowerState::Active),
        ("UNAVAILABLE", UNAVAILABLE, FollowerState::Unavailable),
        ("LOCKED_ACTIVE", LOCKED_ACTIVE, FollowerState::LockedActive),
        ("SUSPENDED", SUSPENDED, FollowerState::Suspended),
        ("AVAILABLE", AVAILABLE, FollowerState::Available),
    ];
    for (case, number, state) in cases {
        set_state(&mut w, a, number);
        let expected = FollowerInfo {
            state,
            sub_state: 4,
            locked: true,
            follows_leader: false,
        };
        assert_eq!(record(&w, a).copied(), Some(expected), "{case}");
        assert_eq!(pool(&w), [hero, a, b], "{case}");
        assert_eq!(PartyTactics::of(&w, a).unwrap().rows().len(), 9, "{case}");
        assert_eq!(w.interface().quickbars[&a].current, 3, "{case}: party data kept");
    }
}

/// When a creature with party data joins the pool, the party shall immediately give it the party's auto-level default
/// unless its own is forced (2). [AddToPool 0x0063A020: 0x0063A0A4, 0x0063A0C1; SetAutoLevelUp 0x00719B10]
#[test]
fn a_creature_joining_the_pool_takes_the_auto_level_default() {
    let (mut w, _) = hero_alone();
    w.party_state_mut().auto_level_default = true;
    let [fresh, with_data, forced] = ["a", "b", "c"].map(|t| stranger(&mut w, t));
    for o in [with_data, forced] {
        w.interface_mut().quickbars.entry(o).or_default();
    }
    w.interface_mut().auto_level_up.insert(with_data, 0);
    w.interface_mut().auto_level_up.insert(forced, 2);
    for o in [fresh, with_data, forced] {
        set_state(&mut w, o, AVAILABLE);
    }
    // (case, creature, its auto level-up after)
    for (case, o, after) in [
        ("no party data", fresh, 0),
        ("party data", with_data, 1),
        ("forced", forced, 2),
    ] {
        assert_eq!(
            w.interface().auto_level_up.get(&o).copied().unwrap_or(0),
            after,
            "{case}"
        );
    }
}

/// When a creature joins the pool, the party shall immediately take its name as the hero's for rank 1, else as the
/// dog's for the tag gen00fl_dog, spelled exactly so. [AddToPool 0x0063A020: 0x0063A14D, SetHero 0x00630240,
/// 0x0063A15E, 0x0063A160 `operator==` 0x004C0E10, 0x0063A172]
#[test]
fn a_creature_joining_the_pool_names_the_hero_or_the_dog() {
    // (case, tag, rank, name, the hero's name after, the dog's name after)
    let cases: [(&str, &str, i32, &str, &str, &str); 5] = [
        ("rank 2", "b", 2, "Other", "", ""),
        ("another follower", "gen00fl_alistair", 2, "Alistair", "", ""),
        ("the dog", "gen00fl_dog", 2, "Barkspawn", "", "Barkspawn"),
        ("the tag in capitals", "GEN00FL_DOG", 2, "Barkspawn", "", ""),
        ("rank 1", "a", 1, "Star", "Star", ""),
    ];
    for (case, tag, r, name, first, dog) in cases {
        let (mut w, _) = hero_alone();
        let c = stranger(&mut w, tag);
        w.get_mut(c).unwrap().name.text = Some(name.to_string());
        rank(&mut w, c, r);
        set_state(&mut w, c, AVAILABLE);
        assert_eq!(
            (w.party_state().names.first.as_str(), w.party_state().names.dog.as_str()),
            (first, dog),
            "{case}"
        );
    }
    let (mut w, _) = hero_alone();
    let dog = stranger(&mut w, "gen00fl_dog");
    w.get_mut(dog).unwrap().name.text = Some("Rex".to_string());
    rank(&mut w, dog, 1);
    set_state(&mut w, dog, AVAILABLE);
    assert_eq!(
        (w.party_state().names.first.as_str(), w.party_state().names.dog.as_str()),
        ("Rex", "")
    );
}

// Benching and leaving.

/// When an active member that is not the sole one is given state 2, 3 or 5, the party shall immediately take it out of
/// the active list and keep it in the pool with that state, its tactics and its group. [SetFollowerState 0x0063B9A0,
/// Remove 0x006377E0: 0x00637828, 0x0063783A, 0x006378F8, 0x0063790F..0x0063791A]
#[test]
fn benching_a_member_takes_it_out_of_the_active_party_and_keeps_it_in_the_pool() {
    for (case, number) in [
        ("AVAILABLE", AVAILABLE),
        ("UNAVAILABLE", UNAVAILABLE),
        ("SUSPENDED", SUSPENDED),
    ] {
        let (mut w, hero, a, b) = hero_a_b();
        PartyTactics::restore(&mut w, a, &used_tactics());
        let kept = tactics_of(&w, a);
        w.model_state_mut(a).unwrap().unavailable_levels = 3;
        w.forget_told::<crate::gui::LevelUpNotice>();
        assert_eq!(ai_level(&w, a), AI_MEMBER);
        set_state(&mut w, a, number);
        assert_eq!(members(&w), [hero, b], "{case}");
        assert_eq!(pool(&w), [hero, a, b], "{case}");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, a), number, "{case}");
        assert_eq!(ask(&mut w, IS_FOLLOWER, a), 0, "{case}");
        assert_eq!(tactics_of(&w, a), kept, "{case}");
        assert_eq!(ask(&mut w, GET_GROUP_ID, a), 0, "{case}: the group stays");
        assert_eq!(level_up_notices_told(&w), [(a, false)], "{case}");
        assert_eq!(ai_level(&w, a), 1, "{case}: the area's base level");
        assert_eq!(
            (lod(&w, a), w.model_state(a).unwrap().unavailable_levels),
            (LOD_CLASS_LEFT, 0),
            "{case}"
        );
        assert_eq!(selection(&w), [hero], "{case}");
    }
    // The hero too: out of the active party, in the pool; back at the head.
    let (mut w, hero, a, b) = hero_a_b();
    set_state(&mut w, hero, UNAVAILABLE);
    assert_eq!(lists(&w), (vec![a, b], vec![hero, a, b]));
    set_state(&mut w, hero, ACTIVE);
    assert_eq!(members(&w), [hero, a, b]);
}

/// When a creature outside the active party is given state 2, 3 or 5, the party shall immediately put it last in the
/// pool with that state and change nothing else. [Remove 0x006377E0 answering true at 0x006377F8, AddToPool 0x0063A020]
#[test]
fn benching_a_creature_outside_the_active_party_puts_it_in_the_pool_alone() {
    for (case, number) in [
        ("AVAILABLE", AVAILABLE),
        ("UNAVAILABLE", UNAVAILABLE),
        ("SUSPENDED", SUSPENDED),
    ] {
        let (mut w, hero, f) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        w.forget_told::<crate::gui::LevelUpNotice>();
        set_follower_state(&mut w, g, number);
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, g), number, "{case}");
        assert_eq!(pool(&w), [hero, f, g], "{case}");
        assert_eq!(members(&w), [hero, f], "{case}");
        assert_eq!(selection(&w), [hero], "{case}");
        assert!(level_up_notices_told(&w).is_empty(), "{case}");
    }
}

/// When a pool member is given state 0 and no refusal holds, the party shall immediately take it out of both lists and
/// erase its record, tactics and party data, giving it an empty backpack of its own. [RemoveFromPartyPool 0x0063B8B0:
/// 0x0063B92E, 0x0063B93E, DestroyTactics 0x006A3710, CreateBackpack 0x006A29A0, UnregisterAttributes 0x00719B70;
/// EnsurePartyData 0x0071CCD0, LoadHeroicDefinitions 0x007966D0; ScriptCommand::REMOVEFROMPARTY 0x0065E5C0]
#[test]
fn leaving_takes_a_creature_out_of_the_pool_with_its_record_tactics_and_party_data() {
    // (case, the state it holds before, whether RemoveFromParty takes it out)
    let cases = [
        ("an active member", ACTIVE, false),
        ("a benched member", UNAVAILABLE, false),
        ("RemoveFromParty", ACTIVE, true),
    ];
    for (case, before, by_command) in cases {
        let (mut w, hero) = hero_alone();
        let party = w.party();
        let a = follower(&mut w, "a", AVAILABLE);
        let f = stranger(&mut w, "f");
        w.holdings_mut(f).unwrap().purse.money = 50;
        set_state(&mut w, f, before);
        let c = follower(&mut w, "c", AVAILABLE);
        PartyTactics::restore(&mut w, f, &used_tactics());
        w.abilities_mut(f)
            .unwrap()
            .give(crate::game::abilities::held::AbilityType::Talent, 5);
        w.interface_mut().auto_level_up.insert(f, 1);
        w.party_state_mut().item_abilities.insert(f, Vec::new());
        w.interface_mut().quickbars.get_mut(&f).unwrap().current = 3;
        w.store_property(f, HEROIC, crate::world::properties::BASE, 7.0);
        if by_command {
            call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        } else {
            set_state(&mut w, f, 0);
        }
        assert_eq!(lists(&w), (vec![hero], vec![hero, a, c]), "{case}");
        assert_eq!(record(&w, f), None, "{case}");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, f), 0, "{case}");
        assert_eq!(tactics_of(&w, f), None, "{case}");
        assert_eq!(call(&mut w, f, GET_NUM_TACTICS, &[O(f)]), [I(0)], "{case}");
        assert!(!w.interface().quickbars.contains_key(&f), "{case}");
        assert!(!w.interface().auto_level_up.contains_key(&f), "{case}");
        assert!(!w.party_state().item_abilities.contains_key(&f), "{case}");
        assert!(w.abilities(f).unwrap().holds(5), "{case}");
        assert_eq!((w.pack_of(f), w.money(f), w.money(party)), (f, 0, 50), "{case}");
        assert!(w.holdings(f).unwrap().inventory.is_empty(), "{case}");
        set_state(&mut w, f, ACTIVE);
        assert_eq!(
            tactics_of(&w, f),
            Some(PartyTactics::default().record()),
            "{case}: new tactics"
        );
        let fresh = crate::gui::quickbar::Quickbar::default().current;
        assert_eq!(w.interface().quickbars[&f].current, fresh, "{case}: party data afresh");
        assert_ne!(w.property(f, HEROIC, crate::world::properties::BASE), 7.0, "{case}");
    }
    // The hero is left be by RemoveFromParty.
    let (mut w, hero) = hero_alone();
    call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
    assert_eq!(lists(&w), (vec![hero], vec![hero]));
}

/// If a creature of rank 1 or the pool's last member is given state 0, then the party shall immediately keep it in the
/// pool with its record as it was. [RemoveFromPartyPool 0x0063B8B0: 0x0063B8D2, 0x0063B905, 0x0063B90E]
#[test]
fn leaving_is_refused_for_rank_1_and_the_pools_last_member() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    set_state(&mut w, hero, 0);
    assert_eq!(members(&w), [a], "the hero: out of the active party");
    assert!(pool(&w).contains(&hero));
    assert_eq!(
        (ask(&mut w, GET_FOLLOWER_STATE, hero), ask(&mut w, IS_FOLLOWER, hero)),
        (ACTIVE, 0)
    );
    assert!(w.interface().quickbars.contains_key(&hero));

    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", AVAILABLE);
    rank(&mut w, a, 1);
    set_state(&mut w, a, 0);
    assert_eq!(pool(&w), [hero, a], "any rank 1");
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, a), AVAILABLE);
    assert!(w.interface().quickbars.contains_key(&a));

    // (case, whether the hero is destroyed rather than a new party made)
    for (case, hero_destroyed) in [("a new party's only member", false), ("the hero destroyed", true)] {
        let (mut w, hero) = hero_alone();
        if !hero_destroyed {
            w.create_party();
        }
        let c = follower(&mut w, "c", AVAILABLE);
        if hero_destroyed {
            w.destroy(hero);
        }
        assert_eq!(pool(&w), [c], "{case}");
        set_follower_state(&mut w, c, 0);
        assert_eq!(pool(&w), [c], "{case}");
        assert_eq!(
            crate::game::party::membership::follower_state(&w, c),
            AVAILABLE,
            "{case}"
        );
    }

    let (mut w, hero, f) = hero_and_follower();
    let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
    set_follower_state(&mut w, g, 0);
    assert_eq!(lists(&w), (vec![hero, f], vec![hero, f]), "outside the pool");
    assert_eq!((record(&w, g), tactics_of(&w, g)), (None, None));
}

/// If the active party's sole member is given state 0, 2, 3 or 5, then the party shall immediately change nothing.
/// [Remove 0x006377E0: 0x00637805..0x0063781D; SetFollowerState 0x0063B9C2, 0x0063B9FA]
#[test]
fn the_sole_active_member_is_never_taken_out() {
    for (case, number) in [
        ("0", 0),
        ("AVAILABLE", AVAILABLE),
        ("UNAVAILABLE", UNAVAILABLE),
        ("SUSPENDED", SUSPENDED),
    ] {
        let (mut w, hero, f) = sole_follower();
        PartyTactics::restore(&mut w, f, &used_tactics());
        let kept = tactics_of(&w, f);
        assert_ne!(
            kept,
            Some(PartyTactics::default().record()),
            "fixture: tactics of its own"
        );
        w.forget_told::<crate::gui::LevelUpNotice>();
        set_follower_state(&mut w, f, number);
        assert_eq!(lists(&w), (vec![f], vec![hero, f]), "{case}");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, f), ACTIVE, "{case}");
        assert_eq!(selection(&w), [f], "{case}");
        assert_eq!(lod(&w, f), LOD_CLASS_PARTY, "{case}");
        assert_eq!(tactics_of(&w, f), kept, "{case}");
        assert!(level_up_notices_told(&w).is_empty(), "{case}");

        let (mut w, hero) = hero_alone();
        set_state(&mut w, hero, number);
        assert_eq!(members(&w), [hero], "{case}: the hero alone");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, hero), ACTIVE, "{case}: the hero alone");
    }
}

/// If SetFollowerState is given 4, 6, a number above 7 or below 0, or no creature, then the party shall immediately
/// change nothing. [SetFollowerState 0x0063B9A0: 0x0063B9AB, 0x0063BA06; Add 0x00637560 at 0x0063757E]
#[test]
fn other_numbers_and_other_objects_change_nothing() {
    for number in [4, 6, 8, 100, -1] {
        let (mut w, hero) = hero_alone();
        let c = follower(&mut w, "c", AVAILABLE);
        let s = stranger(&mut w, "s");
        set_state(&mut w, c, number);
        set_state(&mut w, s, number);
        assert_eq!(lists(&w), (vec![hero], vec![hero, c]), "{number}");
        assert_eq!(
            (record(&w, c).copied(), record(&w, s).copied()),
            (Some(FollowerInfo::new(FollowerState::Available)), None),
            "{number}"
        );
    }
    let (mut w, hero) = hero_alone();
    let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
    for number in [ACTIVE, AVAILABLE] {
        set_state(&mut w, chest, number);
    }
    assert_eq!(lists(&w), (vec![hero], vec![hero]), "a placeable");
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, chest), 0);
}

/// When a non-party follower is given ACTIVE, the party shall immediately put it in the pool and never in the active
/// party. [Add 0x00637560 refusing at 0x006375AB; IsInParty 0x00631830; IsNonPartyFollower 0x00631870]
#[test]
fn a_non_party_follower_given_active_is_in_the_pool_alone() {
    let (mut w, hero) = hero_alone();
    let c = stranger(&mut w, "c");
    assert!(add_non_party_follower(&mut functions(&mut w).game, c));
    w.standing_mut(c).unwrap().allegiance.group = OTHER_GROUP;
    set_state(&mut w, c, ACTIVE);
    assert!(pool(&w).contains(&c) && !members(&w).contains(&c));
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, c), ACTIVE);
    assert_eq!(ask(&mut w, IS_FOLLOWER, c), 0);
    assert_eq!(ask(&mut w, GET_GROUP_ID, c), OTHER_GROUP);
    assert!(is_non_party_follower(&w, c));
    call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(c)]);
    assert_eq!(ask(&mut w, IS_FOLLOWER, c), 0);
    assert!(!members(&w).contains(&c));
}

// The active party's order and its first member.

/// When a creature joins the active party, the party shall immediately list it first for rank 1 or the leader, last for
/// rank 0, else before the first member of a higher rank. [Add 0x00637560: 0x00637590, 0x006375E3, 0x006375F5,
/// 0x006375FE, 0x00637618..0x0063765A, 0x00637643; InitMembers 0x006B4070]
#[test]
fn members_join_in_the_order_of_their_rank() {
    let (mut w, _) = hero_alone();
    // (case, the joiner's tag, its rank or none set, the active party after)
    let cases: [(&str, &str, Option<i32>, &[&str]); 10] = [
        ("rank 2 after the hero", "two", Some(2), &["hero", "two"]),
        (
            "rank 5, none higher, at the end",
            "five",
            Some(5),
            &["hero", "two", "five"],
        ),
        (
            "before the first higher",
            "three",
            Some(3),
            &["hero", "two", "three", "five"],
        ),
        (
            "after an equal",
            "five too",
            Some(5),
            &["hero", "two", "three", "five", "five too"],
        ),
        (
            "rank 0 at the end",
            "zero",
            Some(0),
            &["hero", "two", "three", "five", "five too", "zero"],
        ),
        (
            "none set is rank 0",
            "untyped",
            None,
            &["hero", "two", "three", "five", "five too", "zero", "untyped"],
        ),
        (
            "rank 0 is not higher",
            "nine",
            Some(9),
            &["hero", "two", "three", "five", "five too", "zero", "untyped", "nine"],
        ),
        (
            "an unsigned byte",
            "high",
            Some(0x80),
            &[
                "hero", "two", "three", "five", "five too", "zero", "untyped", "nine", "high",
            ],
        ),
        (
            "below 0x80",
            "ten",
            Some(10),
            &[
                "hero", "two", "three", "five", "five too", "zero", "untyped", "nine", "ten", "high",
            ],
        ),
        (
            "rank 1 at the head",
            "one",
            Some(1),
            &[
                "one", "hero", "two", "three", "five", "five too", "zero", "untyped", "nine", "ten", "high",
            ],
        ),
    ];
    for (case, tag, r, after) in cases {
        let c = stranger(&mut w, tag);
        if let Some(r) = r {
            rank(&mut w, c, r);
        }
        set_state(&mut w, c, ACTIVE);
        assert_eq!(order(&w), after, "{case}");
    }

    let (mut w, hero) = hero_alone();
    let a = stranger(&mut w, "a");
    rank(&mut w, a, 2);
    set_state(&mut w, a, ACTIVE);
    let named = stranger(&mut w, "named");
    rank(&mut w, named, 0);
    call(&mut w, hero, SET_PARTY_LEADER, &[O(named)]);
    set_state(&mut w, named, ACTIVE);
    assert_eq!(members(&w), [named, hero, a], "the leader first, whatever its rank");

    let (mut w, _) = hero_alone();
    for t in ["ahead", "gone", "behind"] {
        let c = stranger(&mut w, t);
        rank(&mut w, c, 2);
        set_state(&mut w, c, ACTIVE);
    }
    let gone = members(&w)[2];
    w.destroy(gone);
    let four = stranger(&mut w, "four");
    rank(&mut w, four, 4);
    set_state(&mut w, four, ACTIVE);
    assert_eq!(order(&w), ["hero", "ahead", "behind", "four"], "a gone id passed over");

    let (mut w, hero) = hero_alone();
    let [a, b] = ["a", "b"].map(|t| follower(&mut w, t, ACTIVE));
    w.standing_mut(a).unwrap().allegiance.group = OTHER_GROUP;
    set_state(&mut w, a, ACTIVE);
    assert_eq!(members(&w), [hero, a, b], "listed once, in its place");
    assert_eq!(ask(&mut w, GET_GROUP_ID, a), OTHER_GROUP, "refused before its group");
    set_state(&mut w, a, AVAILABLE);
    set_state(&mut w, a, ACTIVE);
    assert_eq!(members(&w), [hero, b, a], "joining again goes by the rule");
}

/// When the first creature joins an empty active party, the party shall immediately make it the leader and the whole
/// selection. [Add 0x00637560: 0x0063769E, 0x006376B3, 0x006376BB]
#[test]
fn the_first_to_join_an_empty_party_leads_and_is_selected() {
    let (mut w, _) = hero_alone();
    w.create_party();
    assert!(members(&w).is_empty());
    let c = follower(&mut w, "c", ACTIVE);
    assert_eq!(
        (leader(w.party_state()), selection(&w), controlled(w.party_state())),
        (c, vec![c], c)
    );
    let d = follower(&mut w, "d", ACTIVE);
    assert_eq!(
        (leader(w.party_state()), selection(&w), members(&w)),
        (c, vec![c], vec![c, d])
    );
}

/// When a selected creature leaves the active party, the party shall immediately take it out of the selection, which
/// becomes the active list's head if it held control. [Remove 0x006377E0: 0x00637853..0x00637882,
/// 0x00637972..0x0063798C]
#[test]
fn the_controlled_creature_leaving_gives_control_to_the_head_of_the_list() {
    let (mut w, hero, a, _) = hero_a_b();
    set_selection(&mut w, a, false);
    set_state(&mut w, a, AVAILABLE);
    assert_eq!(selection(&w), [hero]);
    assert_eq!(ai_level(&w, hero), AI_CONTROLLED);

    let (mut w, hero, _, b) = hero_a_b();
    set_leader(&mut w, b);
    set_state(&mut w, hero, UNAVAILABLE);
    assert_eq!(control(&w), (vec![b], b), "the list's head");

    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    set_selection(&mut w, a, false);
    w.set_dead_for_test(hero, true);
    set_state(&mut w, a, AVAILABLE);
    assert_eq!(control(&w), (vec![hero], hero), "living or not");

    // (case, whether `a` is selected beside the hero)
    for (case, a_selected) in [("selected", true), ("not selected", false)] {
        let (mut w, hero, a, b) = hero_a_b();
        let other = if a_selected { a } else { b };
        assert!(set_selection_list(&mut w, &[hero, other], true));
        set_state(&mut w, a, AVAILABLE);
        let after = if a_selected { vec![hero] } else { vec![hero, b] };
        assert_eq!(selection(&w), after, "{case}");
        assert_eq!(controlled(w.party_state()), hero, "{case}");
    }
}

// The leader.

/// When SetPartyLeader names a creature, the party shall immediately make it the leader and, if it is in the active
/// list, move it to the head. [ForScript_SetPartyLeader 0x00636180: 0x00636199, 0x006361AF, 0x006361EE,
/// 0x00636214..0x0063622D; SetPartyLeader 0x0066135A; Load 0x00637EDD; SetSelection 0x006368F0]
#[test]
fn set_party_leader_makes_the_leader_and_moves_it_to_the_head_once() {
    let (mut w, hero) = hero_alone();
    let [a, b, c] = ["a", "b", "c"].map(|t| follower(&mut w, t, ACTIVE));
    let pooled = follower(&mut w, "p", AVAILABLE);
    let out = stranger(&mut w, "out");
    call(&mut w, hero, SET_PARTY_LEADER, &[O(b)]);
    assert_eq!(ask_object(&mut w, GET_PARTY_LEADER), b);
    assert_eq!(members(&w), [b, hero, a, c]);
    for_script_set_party_leader(&mut w, c);
    assert_eq!(members(&w), [c, b, hero, a], "the displaced keep their order");
    for_script_set_party_leader(&mut w, c);
    assert_eq!(members(&w), [c, b, hero, a], "already first");
    assert_eq!(controlled(w.party_state()), hero, "the selection stays");
    for o in [pooled, out] {
        for_script_set_party_leader(&mut w, o);
        assert_eq!(
            (leader(w.party_state()), members(&w)),
            (o, vec![c, b, hero, a]),
            "not added: {o}"
        );
    }
    for_script_set_party_leader(&mut w, c);
    let late = follower(&mut w, "late", ACTIVE);
    assert_eq!(members(&w), [c, b, hero, a, late], "a later join by the rule");
    set_selection(&mut w, a, false);
    assert_eq!(ask_object(&mut w, GET_PARTY_LEADER), c, "control switched");
    set_state(&mut w, c, AVAILABLE);
    assert_eq!(
        (members(&w), leader(w.party_state())),
        (vec![b, hero, a, late], c),
        "the leader leaving stays the leader"
    );

    let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
    let (before, talk) = (members(&w), w.party_state().talk_female);
    for o in [thing, OBJECT_INVALID, 9999] {
        for_script_set_party_leader(&mut w, o);
        restore_selected(&mut w, OBJECT_INVALID, o);
        assert_eq!(
            (leader(w.party_state()), members(&w), w.party_state().talk_female),
            (c, before.clone(), talk),
            "{o}"
        );
    }

    let (mut w, hero, a, b) = hero_a_b();
    restore_selected(&mut w, OBJECT_INVALID, b);
    assert_eq!(
        (leader(w.party_state()), members(&w), selection(&w)),
        (b, vec![b, hero, a], vec![hero]),
        "a load's leader"
    );
}

/// When SetPartyLeader names a creature, the party shall immediately order the talk tables female for gender 2 and male
/// for any other. [ForScript_SetPartyLeader 0x00636180: 0x006361B7, CTlkTable::SetGender 0x006361D5]
#[test]
fn set_party_leader_orders_the_talk_tables_by_the_leaders_gender() {
    let (mut w, hero) = hero_alone();
    let woman = follower(&mut w, "w", ACTIVE);
    w.creature_data_mut(woman).identity.gender = crate::gui::portrait::GENDER_FEMALE;
    let man = stranger(&mut w, "m");
    w.creature_data_mut(man).identity.gender = 1;
    let unset = stranger(&mut w, "u");
    assert_eq!(w.party_state().talk_female, None, "the hero's, until named");
    // (case, how, creature, female after)
    let cases: [(&str, bool, u32, bool); 5] = [
        ("female", true, woman, true),
        ("male", true, man, false),
        ("female again", false, woman, true),
        ("no gender", false, unset, false),
        ("a load's female leader", false, woman, true),
    ];
    for (case, by_command, o, female) in cases {
        if by_command {
            call(&mut w, hero, SET_PARTY_LEADER, &[O(o)]);
        } else if case.starts_with("a load") {
            restore_selected(&mut w, OBJECT_INVALID, o);
        } else {
            for_script_set_party_leader(&mut w, o);
        }
        assert_eq!(w.party_state().talk_female, Some(female), "{case}");
    }
    assert_eq!(
        w.told::<crate::game::party::TalkGender>(),
        cases
            .iter()
            .map(|&(_, _, _, female)| crate::game::party::TalkGender(female))
            .collect::<Vec<_>>(),
        "every SetPartyLeader call tells TalkGender in order"
    );
    // Repeated same-gender calls each emit their own TalkGender message.
    w.forget_told::<crate::game::party::TalkGender>();
    for_script_set_party_leader(&mut w, woman);
    for_script_set_party_leader(&mut w, woman);
    assert_eq!(
        w.told::<crate::game::party::TalkGender>(),
        vec![
            crate::game::party::TalkGender(true),
            crate::game::party::TalkGender(true)
        ]
    );
}

// What scripts read.

/// When a script asks GetFollowerState of an id, the party shall immediately answer its record's state, or 0 with no
/// record. [ForScript_GetFollowerState 0x00632810: 0x0063284F, 0x00632863; GetFollowerState 0x0065E670; RestoreState
/// 0x006A8AC0]
#[test]
fn get_follower_state_answers_the_records_state_or_0() {
    let (mut w, hero, f) = hero_and_follower();
    let erased = w.add(ObjectType::Creature, "e", "", w.module(), Vec3::ZERO);
    set_follower_state(&mut w, erased, AVAILABLE);
    set_follower_state(&mut w, erased, 0);
    let never = w.add(ObjectType::Creature, "n", "", w.module(), Vec3::ZERO);
    let chest = w.add(ObjectType::Placeable, "chest", "", w.module(), Vec3::ZERO);
    assert_eq!(
        ask(&mut w, GET_FOLLOWER_STATE, hero),
        ACTIVE,
        "the hero from its making"
    );
    // (case, id, the state set first or none, the answer)
    let cases: [(&str, u32, Option<i32>, i32); 10] = [
        ("the hero set", hero, Some(AVAILABLE), AVAILABLE),
        ("the hero set back", hero, Some(ACTIVE), ACTIVE),
        ("ACTIVE", f, None, ACTIVE),
        ("AVAILABLE", f, Some(AVAILABLE), AVAILABLE),
        ("SUSPENDED", f, Some(SUSPENDED), SUSPENDED),
        ("UNAVAILABLE", f, Some(UNAVAILABLE), UNAVAILABLE),
        ("erased", erased, None, 0),
        ("never given one", never, None, 0),
        ("a placeable", chest, None, 0),
        ("no object", 9999, None, 0),
    ];
    for (case, o, set, answer) in cases {
        if let Some(s) = set {
            set_follower_state(&mut w, o, s);
        }
        let before = lists(&w);
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, o), answer, "{case}");
        assert_eq!(lists(&w), before, "{case}: asking changes nothing");
    }
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, OBJECT_INVALID), 0);
}

/// When a script asks IsFollower of an id, the party shall immediately answer TRUE exactly for a creature in the active
/// list. [IsFollower 0x00660CF0, IsInParty 0x00631830, IsActivePartyMember 0x006A2CE0]
#[test]
fn is_follower_answers_true_exactly_for_the_active_list() {
    // (case, the state given, the answer)
    let cases: [(&str, Option<i32>, i32); 7] = [
        ("ACTIVE", Some(ACTIVE), 1),
        ("LOCKED_ACTIVE", Some(LOCKED_ACTIVE), 1),
        ("never a follower", None, 0),
        ("AVAILABLE", Some(AVAILABLE), 0),
        ("UNAVAILABLE", Some(UNAVAILABLE), 0),
        ("SUSPENDED", Some(SUSPENDED), 0),
        ("taken out", Some(0), 0),
    ];
    for (case, state, answer) in cases {
        let (mut w, _) = hero_alone();
        let f = follower(&mut w, "f", ACTIVE);
        let g = stranger(&mut w, "g");
        let o = match state {
            None => g,
            Some(s) => {
                set_state(&mut w, f, s);
                f
            }
        };
        assert_eq!(ask(&mut w, IS_FOLLOWER, o), answer, "{case}");
        assert_eq!(is_active_party_member(&w, o), answer == 1, "{case}");
    }
    let (mut w, hero) = hero_alone();
    assert_eq!(ask(&mut w, IS_FOLLOWER, hero), 1, "the hero from its making");
    let dog = stranger(&mut w, "dog");
    call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]);
    set_state(&mut w, dog, ACTIVE);
    for o in [dog, OBJECT_INVALID, 9999] {
        assert_eq!(ask(&mut w, IS_FOLLOWER, o), 0, "{o}");
        assert!(!is_active_party_member(&w, o), "{o}");
    }
}

/// If there is no party, then the party's queries shall immediately answer that nothing is a member, and nothing shall
/// join. [GetFollowerState 0x0065E6AF, IsFollower 0x00660D20, AddNonPartyFollower 0x006613A0, GetParty 0x006A2CC0,
/// IsActivePartyMember 0x006A2CEA, ~CCCreature 0x006BB109]
#[test]
fn without_a_party_nothing_is_a_member() {
    let (mut w, hero, a, b) = hero_a_b();
    set_follower_state(&mut w, a, AVAILABLE);
    let dog = w.add(ObjectType::Creature, "dog", "", w.place(hero).unwrap().area, Vec3::ZERO);
    w.activity_mut(dog).unwrap().active = false;
    set_selection(&mut w, b, false);
    assert_eq!(get_party(&w), Some(w.party()));
    let party = w.party();
    w.destroy(party);
    assert_eq!(get_party(&w), None);
    for o in [hero, a, OBJECT_INVALID] {
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, o), 0, "{o}");
        assert_eq!(ask(&mut w, IS_FOLLOWER, o), 0, "{o}");
        assert!(!is_active_party_member(&w, o), "{o}");
    }
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(0)]);
    assert!(!is_non_party_follower(&w, dog) && !w.activity(dog).unwrap().is_active());
    w.forget_told::<crate::gui::LevelUpNotice>();
    w.destroy(b);
    assert_eq!(controlled(w.party_state()), b, "nothing taken out");
    assert!(level_up_notices_told(&w).is_empty());

    let (mut w, _) = hero_alone();
    w.create_party();
    assert_eq!(get_party(&w), Some(w.party()), "a party with no member");
    assert!(pool(&w).is_empty() && members(&w).is_empty());
}

/// When a script runs GetFollowerState, IsFollower or AddNonPartyFollower, the command shall immediately pop one object
/// and push one int, or fail with an error if the pop fails. [GetFollowerState 0x0065E687, 0x0065E6C4; IsFollower
/// 0x00660CFF, 0x00660D3C; AddNonPartyFollower 0x00661387..0x006613BE]
#[test]
fn the_membership_commands_pop_one_object_and_push_one_int() {
    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", AVAILABLE);
    let dog = stranger(&mut w, "dog");
    // (command, the object, the answer with a party)
    let cases = [
        (GET_FOLLOWER_STATE, f, AVAILABLE),
        (IS_FOLLOWER, hero, 1),
        (ADD_NON_PARTY_FOLLOWER, dog, 1),
    ];
    for (command, o, answer) in cases {
        assert_eq!(
            run_on(&mut w, command, &[I(5), O(o)], 1),
            (Ok(()), vec![I(5), I(answer)]),
            "{command}"
        );
    }
    assert_eq!(w.party_state().membership.non_party(), [dog]);
    for command in [GET_FOLLOWER_STATE, IS_FOLLOWER, ADD_NON_PARTY_FOLLOWER] {
        let (r, stack) = run_on(&mut w, command, &[], 1);
        assert!(r.is_err() && stack.is_empty(), "{command}: an empty stack");
        assert!(
            run_on(&mut w, command, &[I(dog as i32)], 1).0.is_err(),
            "{command}: an int"
        );
    }
    assert_eq!(
        w.party_state().membership.non_party(),
        [dog],
        "a failed pop lists nothing"
    );
    let party = w.party();
    w.destroy(party);
    for command in [GET_FOLLOWER_STATE, IS_FOLLOWER] {
        assert_eq!(
            run_on(&mut w, command, &[I(5), O(f)], 1),
            (Ok(()), vec![I(5), I(0)]),
            "no party: {command}"
        );
    }
}

/// When creatures are first given a state, the party shall immediately list them in the pool in that order, each
/// keeping its place until it leaves. [AddToPool 0x0063A020 at 0x0063A08B, GetPartyPoolCount 0x0062F9B0,
/// RemoveFromPartyPool 0x0063B92E]
#[test]
fn the_pool_keeps_the_order_of_first_states() {
    let (mut w, hero) = hero_alone();
    let [first, second, third] = ["a", "b", "c"].map(|t| stranger(&mut w, t));
    let _outsider = stranger(&mut w, "d");
    // (case, creature, state, the pool after)
    #[rustfmt::skip]
    let cases: [(&str, u32, i32, Vec<u32>); 7] = [
        ("first state", second, AVAILABLE, vec![hero, second]),
        ("a later first state", first, ACTIVE, vec![hero, second, first]),
        ("another", third, SUSPENDED, vec![hero, second, first, third]),
        ("a later state keeps the place", second, ACTIVE, vec![hero, second, first, third]),
        ("and again", first, UNAVAILABLE, vec![hero, second, first, third]),
        ("taken out", second, 0, vec![hero, first, third]),
        ("appended again", second, AVAILABLE, vec![hero, first, third, second]),
    ];
    for (case, o, state, after) in cases {
        set_state(&mut w, o, state);
        assert_eq!(pool(&w), after, "{case}");
    }
}

// The non-party followers.

/// When AddNonPartyFollower names a creature in neither the list nor the pool, the party shall immediately append it to
/// the list, make it active and answer TRUE; else answer FALSE. [ForScript_AddNonPartyFollower 0x006342E0: 0x006342F8,
/// 0x00634314, 0x0063432F, 0x00634338, 0x00634347, 0x00634352, 0x0063436E, 0x00634378; LoadFromStruct 0x006BEB09]
#[test]
fn add_non_party_follower_lists_a_creature_outside_the_pool() {
    let (mut w, hero) = hero_alone();
    let [a, b] = ["a", "b"].map(|t| stranger(&mut w, t));
    w.activity_mut(a).unwrap().active = false;
    w.model_state_mut(a).unwrap().lod_class = LOD_CLASS_LEFT;
    w.activity_mut(a).unwrap().ai_level.level = -1;
    w.forget_band_pass();
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(b)]), [I(1)]);
    assert!(w.band_pass_asked());
    assert!(add_non_party_follower(&mut functions(&mut w).game, a));
    assert_eq!(w.party_state().membership.non_party(), [b, a]);
    for o in [a, b] {
        let (c, a) = (w.model_state(o).unwrap(), w.activity(o).unwrap());
        assert!(
            a.is_active() && c.lod_class == LOD_CLASS_PARTY && (a.ai_level.level != -1),
            "{o}"
        );
        assert!(!pool(&w).contains(&o) && is_non_party_follower(&w, o));
    }

    let f = follower(&mut w, "f", AVAILABLE);
    w.activity_mut(f).unwrap().active = false;
    let class = lod(&w, f);
    let area = w.place(hero).unwrap().area;
    let thing = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
    w.forget_band_pass();
    // (case, the id)
    let refused = [
        ("listed already", a),
        ("the hero", hero),
        ("a pool member", f),
        ("a placeable", thing),
        ("an area", area),
        ("no object", 9999),
        ("OBJECT_INVALID", OBJECT_INVALID),
    ];
    for (case, o) in refused {
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(o)]), [I(0)], "{case}");
        assert!(!add_non_party_follower(&mut functions(&mut w).game, o), "{case}");
    }
    assert_eq!(w.party_state().membership.non_party(), [b, a]);
    for (_, o) in refused.into_iter().skip(1) {
        assert!(!is_non_party_follower(&w, o), "{o}");
    }
    assert!(!w.band_pass_asked());
    assert!(!w.activity(f).unwrap().is_active() && lod(&w, f) == class);
}

/// When RemoveNonPartyFollower names a listed creature, the party shall immediately take it out of the list, the others
/// keeping their order. [ForScript_RemoveNonPartyFollower 0x00631E00: 0x00631E19, 0x00631E3B, 0x00631E60, 0x00631E79,
/// 0x00631E80; RemoveNonPartyFollower 0x0066141F]
#[test]
fn remove_non_party_follower_takes_a_listed_creature_out() {
    let (mut w, hero, dogs) = non_party_followers(3);
    let dog = dogs[1];
    w.model_state_mut(dog).unwrap().unavailable_levels =
        crate::rendering::model_lod_level::forced_unavailable_levels(2);
    w.creature_data_mut(dog)
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    let held = ai_level(&w, dog);
    assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dog)]).is_empty());
    assert_eq!(w.party_state().membership.non_party(), [dogs[0], dogs[2]]);
    assert!(!is_non_party_follower(&w, dog));
    let c = w.model_state(dog).unwrap();
    assert_eq!(
        (c.lod_class, c.unavailable_levels, w.activity(dog).unwrap().is_active()),
        (LOD_CLASS_LEFT, 0, true)
    );
    let chosen = crate::ai::ai_level::chosen_ai_level(&w, dog);
    assert_ne!(held, chosen, "fixture: the level held is stale");
    assert_eq!(ai_level(&w, dog), chosen);

    let outsider = w.add(ObjectType::Creature, "outsider", "", w.module(), Vec3::ZERO);
    for o in [outsider, dog] {
        {
            let m = w.model_state_mut(o).unwrap();
            m.lod_class = LOD_CLASS_PARTY;
            m.unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
            w.creature_data_mut(o)
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        }
        let held = ai_level(&w, o);
        assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(o)]).is_empty());
        let c = w.model_state(o).unwrap();
        let levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
        assert_eq!(
            (c.lod_class, c.unavailable_levels),
            (LOD_CLASS_PARTY, levels),
            "not listed: {o}"
        );
        assert_eq!(ai_level(&w, o), held, "not listed: {o}");
        assert_eq!(w.party_state().membership.non_party(), [dogs[0], dogs[2]]);
    }
}

/// When an area is unloaded, the party shall immediately take its non-party followers out of the list.
/// [RemovePartyFromArea 0x006C8720, PlaceParty 0x006C73C0, AddNonPartyFollower 0x006342E0]
#[test]
fn a_non_party_follower_stays_with_its_area() {
    let (mut w, hero) = hero_alone();
    let dog = stranger(&mut w, "dog");
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
    assert!(!crate::game::party::membership::travelling(&w).contains(&dog));
    w.unload(&[dog]);
    assert!(w.party_state().membership.non_party().is_empty());
}

// A creature destroyed.

/// When a creature is destroyed while there is a party, the party shall immediately take it out of the active party,
/// the pool and the selection, with no refusal. [~CCCreature 0x006BAFE0: 0x006BB114, 0x006BB120, 0x006BB131,
/// ClearAILevel 0x0064B240; Remove 0x006377E0; RemoveFromPartyPool 0x0063B8B0; CCPlayer::SetControlled 0x0069D554]
#[test]
fn a_destroyed_creature_leaves_the_party_by_force() {
    // The AI level the creature's activity holds as it goes with the creature.
    #[derive(bevy_ecs::resource::Resource, Default)]
    struct LevelAtEnd(Option<i32>);

    let (mut w, hero, a, b) = hero_a_b();
    set_selection(&mut w, a, false);
    w.forget_told::<crate::gui::LevelUpNotice>();
    w.ecs_mut().init_resource::<LevelAtEnd>();
    w.ecs_mut().add_observer(
        |gone: bevy_ecs::observer::On<bevy_ecs::lifecycle::Remove<crate::world::state::activity::Activity>>,
         held: bevy_ecs::system::Query<&crate::world::state::activity::Activity>,
         mut at_end: bevy_ecs::system::ResMut<LevelAtEnd>| {
            at_end.0 = held.get(gone.entity).ok().map(|a| a.ai_level.level);
        },
    );
    assert!(w.destroy(a).is_some());
    assert_eq!(
        (selection(&w), controlled(w.party_state()), members(&w)),
        (vec![hero], hero, vec![hero, b]),
        "the controlled one"
    );
    assert!(!pool(&w).contains(&a));
    assert_eq!(level_up_notices_told(&w), [(a, false)]);
    assert_eq!(w.ecs().resource::<LevelAtEnd>().0, Some(-1));
    assert!((0..=4).all(|level| !w.slice().list(level).contains(&a)));

    let (mut w, hero, a, _) = hero_a_b();
    assert!(set_selection_list(&mut w, &[hero, a], true));
    w.destroy(a);
    assert_eq!(control(&w), (vec![hero], hero), "a selected one");

    let (mut w, _, f) = sole_follower();
    w.destroy(f);
    assert!(members(&w).is_empty() && selection(&w).is_empty(), "the sole member");
    assert_eq!(controlled(w.party_state()), f);

    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", AVAILABLE);
    w.party_state_mut().item_abilities.insert(f, Vec::new());
    w.interface_mut().auto_level_up.insert(f, 1);
    w.forget_told::<crate::gui::LevelUpNotice>();
    w.destroy(f);
    assert!(!pool(&w).contains(&f) && members(&w) == [hero], "a benched one");
    assert!(!w.party_state().item_abilities.contains_key(&f) && !w.interface().auto_level_up.contains_key(&f));
    assert!(level_up_notices_told(&w).is_empty());
}

// The save and the load.

/// When a game is saved, the save shall immediately hold the pool, the active party first in its order, the leader, the
/// controlled creature and the party's options. [WriteToSave 0x006343A0: 0x00634481, 0x006344A0, 0x00634553,
/// 0x0063457D, 0x0063460B, 0x0063463A, 0x00634700, 0x0063473A..0x00634885, 0x00634A86, 0x00634BAE, 0x00634C70;
/// GetControlledCreatureId 0x005D5CAE]
#[test]
fn a_save_writes_the_pool_the_leader_the_controlled_creature_and_the_options() {
    let (mut w, hero) = hero_alone();
    let p = follower(&mut w, "p", AVAILABLE);
    let a = follower(&mut w, "a", ACTIVE);
    let q = follower(&mut w, "q", AVAILABLE);
    let b = follower(&mut w, "b", ACTIVE);
    let saved = write_to_save(&w);
    assert_eq!(
        (saved.pool, saved.leader, saved.selected),
        (vec![a, b, p, q], hero, hero)
    );
    call(&mut w, hero, SET_PARTY_LEADER, &[O(b)]);
    set_selection_list(&mut w, &[a, hero], true);
    set_state(&mut w, hero, UNAVAILABLE);
    let saved = write_to_save(&w);
    assert_eq!((saved.pool, saved.leader, saved.selected), (vec![b, a, p, q], b, a));
    w.party_state_mut().selection.put(&[]);
    assert_eq!(write_to_save(&w).selected, OBJECT_INVALID, "none controlled");

    w.conversation_state_mut().lines_spoken = vec![30, 10, 20];
    w.party_state_mut().auto_level_default = true;
    w.party_state_mut().quickbar_locked = false;
    w.party_state_mut().hold = true;
    w.party_state_mut().run = false;
    w.party_state_mut().quickbar_expand = 40.0;
    w.interface_mut().party_picker = 1;
    w.party_state_mut().backpack_sort = 2;
    for (item, slot, weapon_set) in [(30, 3, 0), (10, 1, 1), (20, 2, 0)] {
        let stored = crate::game::party::stored_items::StoredItem {
            owner: hero,
            slot,
            weapon_set,
        };
        w.party_state_mut().stored_items.insert(item, stored);
    }
    let s = write_to_save(&w);
    assert_eq!(s.seen_lines, [30, 10, 20]);
    let options = (s.auto_level_default, s.quickbar_locked, s.hold_positions, s.run);
    assert_eq!(options, (true, false, true, false));
    assert_eq!((s.quickbar_expand, s.picker_gui_status, s.backpack_sort), (40.0, 1, 2));
    let items: Vec<(u32, u32, u32)> = s
        .stored_items
        .iter()
        .map(|(i, st)| (*i, st.slot, st.weapon_set))
        .collect();
    assert_eq!(items, [(10, 1, 1), (20, 2, 0), (30, 3, 0)]);

    let (mut w, _) = hero_alone();
    let party = w.party();
    let data = ["plot", "first", "old", "second", "old_plot"]
        .into_iter()
        .fold(crate::test_support::TableRows::default(), |rows, resref| {
            rows.item(resref, 1)
        });
    let [plot, first, old, second, old_plot] = {
        let mut f = functions(&mut w);
        f.game.tables = &data;
        ["plot", "first", "old", "second", "old_plot"].map(|resref| {
            let item = crate::game::items::saved::SavedItem {
                resref: resref.into(),
                stack: 1,
                ..Default::default()
            };
            crate::game::items::saved::restore_item(&mut f.game, party, &item, crate::game::items::saved::Holding::Pack)
                .unwrap()
        })
    };
    // (item, plot, newly acquired)
    for (id, is_plot, new) in [
        (plot, true, true),
        (first, false, true),
        (old, false, false),
        (second, false, true),
        (old_plot, true, false),
    ] {
        let data = w.item_mut(id).unwrap();
        data.plot = is_plot;
        data.newly_acquired = new;
    }
    assert_eq!(write_to_save(&w).new_items, [first, second, plot]);
}

/// When a game is loaded, the party shall immediately join the saved creatures by their states in this order: the
/// file's, then set the saved leader, then select the saved controlled creature. [Load 0x00637D50:
/// 0x00637EB8..0x00637F0D; LoadFromStruct 0x006BE980: 0x006BEA63..0x006BEA74; RestoreSelection 0x00638560]
#[test]
fn a_load_rebuilds_the_party_from_the_saved_states() {
    let (mut w, hero) = hero_alone();
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|t| stranger(&mut w, t));
    rank(&mut w, a, 3);
    rank(&mut w, c, 2);
    empty_for_load(&mut w);
    for (o, state) in [(hero, ACTIVE), (a, ACTIVE), (b, UNAVAILABLE), (c, ACTIVE), (d, 0)] {
        set_follower_state(&mut w, o, state);
    }
    assert_eq!(members(&w), [hero, c, a], "by rank, not the saved order");
    restore_selected(&mut w, a, c);
    assert_eq!(members(&w), [c, hero, a], "the leader first, then by rank");
    assert_eq!(pool(&w), [hero, a, b, c], "a state of 0 joins nothing");
    assert_eq!((leader(w.party_state()), selection(&w)), (c, vec![a]));
    restore_selected(&mut w, OBJECT_INVALID, c);
    assert_eq!(selection(&w), [a], "none saved leaves the selection");

    // (state, saved active, active after)
    for state in [ACTIVE, LOCKED_ACTIVE] {
        assert!(load_from_struct_active(false, state), "{state}");
    }
    for state in [0, AVAILABLE, UNAVAILABLE, SUSPENDED] {
        assert!(!load_from_struct_active(false, state), "{state}");
        assert!(load_from_struct_active(true, state), "{state}");
    }
}

/// When the camera asks for the party's members, the party shall immediately answer the active list in its order, each
/// marked with whether it is selected, and none with no party. [CollectActivePartyMembers 0x00770E80: 0x00770EC6,
/// 0x00770EE5, 0x00770F62]
#[test]
fn the_cameras_members_are_the_active_list_with_the_selected_marked() {
    let (mut w, hero, a, b) = hero_a_b();
    set_leader(&mut w, b);
    w.party_state_mut().selection.put(&[b, hero]);
    let party = Some(w.party_state());
    assert_eq!(
        collect_active_party_members(party),
        [(b, true), (hero, true), (a, false)]
    );
    assert!(collect_active_party_members(None).is_empty(), "no party");
    w.party_state_mut().selection.put(&[]);
    assert!(
        collect_active_party_members(Some(w.party_state()))
            .iter()
            .all(|&(_, s)| !s)
    );
}

#[test]
fn dog_joining_the_pool_resolves_tlk_strref() {
    let (mut w, _) = hero_alone();
    let dog = stranger(&mut w, "gen00fl_dog");
    w.get_mut(dog).unwrap().name = crate::world::state::object::TlkString {
        strref: Some(99),
        text: None,
    };
    let strings = crate::test_support::Strings::default().string(99, "Mabari");
    let mut game = crate::game::Game::new(&mut w, &strings, None);
    crate::game::party::membership::script_backend_set_follower_state(&mut game, dog, AVAILABLE);
    assert_eq!(w.party_state().names.dog, "Mabari");
}

#[test]
fn leaving_the_pool_resets_personal_holdings_and_keeps_equipment() {
    let (mut w, _, a, _) = hero_a_b();
    let sword = w.add(ObjectType::Item, "sword", "sword", a, Vec3::ZERO);
    let stowed = w.add(ObjectType::Item, "axe", "axe", a, Vec3::ZERO);
    let stale = w.add(ObjectType::Item, "stale", "stale", a, Vec3::ZERO);
    {
        let h = w.holdings_mut(a).unwrap();
        h.equipped.insert(0, sword);
        h.weapon_sets.insert((1, 0), stowed);
        h.inventory.push(stale);
        h.recipes.push(42);
        h.purse.money = 123;
        h.purse.max_slots = 10;
    }
    set_state(&mut w, a, 0);
    let h = w.holdings(a).unwrap();
    assert!(h.inventory.is_empty());
    assert!(h.recipes.is_empty());
    assert_eq!(h.purse, crate::world::state::object::Purse::default());
    assert_eq!(h.equipped.get(&0), Some(&sword));
    assert_eq!(h.weapon_sets.get(&(1, 0)), Some(&stowed));
}

#[test]
fn write_to_save_reads_new_items_from_the_party_object_even_when_hero_is_outside_pool() {
    let (mut w, _) = hero_alone();
    let party = w.party();
    let item = w.add(ObjectType::Item, "ring", "ring", party, Vec3::ZERO);
    let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
    data.owner = party;
    data.newly_acquired = true;
    w.insert_part(item, data);
    w.holdings_mut(party).unwrap().inventory.push(item);

    empty_for_load(&mut w);
    assert_eq!(write_to_save(&w).new_items, [item]);
}
