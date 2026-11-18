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
use crate::rendering::model_lod_level::{LOD_CLASS_CONSTRUCTED, LOD_CLASS_LEFT, LOD_CLASS_PARTY};
use crate::scripting::commands::names::{ADD_NON_PARTY_FOLLOWER, ADD_TO_PARTY, GET_NUM_TACTICS, REMOVE_FROM_PARTY};
use crate::scripting::machine::{Host, Machine};
use crate::scripting::value::Value;

/// Fixture: a group id that is not the party's (`PARTY_GROUP`, 0).
const OTHER_GROUP: i32 = 3;

/// Fixture: Survival's second rank (abilities 100051 to 100054, `perception::refresh_survival`).
const SURVIVAL_RANK_2: i32 = 100_052;

/// Fixture: the first heroic property, id 1000 (HeroicStats row 0, `LoadHeroicDefinitions` 0x007966D0).
const HEROIC: i32 = 1000;

/// A script command run on a machine holding `stack` (its last cell on top) with `args` arguments, as the exe's handler
/// is entered: what it answered and what the stack holds after.
fn run_on(w: &mut World, command: u16, stack: &[Value], args: u8) -> (Result<(), String>, Vec<Value>) {
    let mut m = Machine::default();
    for v in stack {
        m.push(v.clone());
    }
    let r = Host::call(&mut Functions::new(w), &mut m, command, args);
    (r, m.stack().to_vec())
}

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

/// The active party read as names.
fn order(w: &World) -> Vec<String> {
    tags(w, &members(w))
}

fn lod(w: &World, o: u32) -> i32 {
    w.get(o).unwrap().lod_class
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
    PartyTactics::of(w, o).map(|t| t.record())
}

// Joining.

/// When SetFollowerState gives a creature outside the pool state 1 or 7 (or AddToParty adds it), the party shall
/// immediately append it to the pool with a new record {that state, sub-state 0, unlocked, following the leader}, new
/// tactics, the party's inventory (its money added to the party's purse, none left its own), new party data and the
/// hero's item abilities, so GetFollowerState answers the state. [SetFollowerState 0x0063B9A0, AddToPool 0x0063A020,
/// EnsurePartyTactics 0x006A9030, JoinPartyInventory 0x006A8C10, EnsurePartyData 0x0071CCD0, GuiAbilitiesAddIfNotOwner
/// 0x00719B30, ScriptCommand::ADDTOPARTY 0x0065E560]
#[test]
fn a_creature_joining_the_pool_gets_a_record_tactics_and_the_partys_inventory() {
    // (case, how it joins, the state it is given)
    let cases: [(&str, Option<i32>, i32, FollowerState); 3] = [
        ("ACTIVE", Some(ACTIVE), ACTIVE, FollowerState::Active),
        (
            "LOCKED_ACTIVE",
            Some(LOCKED_ACTIVE),
            LOCKED_ACTIVE,
            FollowerState::LockedActive,
        ),
        ("AddToParty", None, ACTIVE, FollowerState::Active),
    ];
    for (case, number, state, held) in cases {
        let (mut w, hero) = hero_alone();
        let party = w.party();
        w.set_money(party, 10);
        let potion = w.add(ObjectType::Item, "potion", "potion", w.module(), Vec3::ZERO);
        let instance = crate::game::party::item_abilities::ItemInstance {
            ability: 5,
            tag: "potion".into(),
            item: potion,
        };
        w.party_state.item_abilities.insert(hero, vec![instance]);
        let a = follower(&mut w, "a", AVAILABLE);
        let c = stranger(&mut w, "c");
        w.get_mut(c).unwrap().state.insert(crate::game::items::money::MONEY, 50);
        assert!(!w.interface.quickbars.contains_key(&c));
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
            Some(&PartyTactics::new(c)),
            "{case}: new tactics"
        );
        assert_eq!(w.pack_of(c), party, "{case}: the party's inventory");
        assert_eq!(w.money(party), 60, "{case}: its money the party's");
        assert_eq!(
            w.get(c).unwrap().state.get(crate::game::items::money::MONEY),
            None,
            "{case}"
        );
        assert!(w.interface.quickbars.contains_key(&c), "{case}: party data");
        let held = w.party_state.item_abilities.get(&c).cloned().unwrap_or_default();
        assert!(
            held.iter().any(|i| i.ability == 5 && i.item == potion),
            "{case}: {held:?}"
        );
    }
}

/// When a creature joins the active party (state 1 or 7), the party shall immediately list it by the join rule, give it
/// the party's group (0), make it active, give it a party member's AI level and the party's level-of-detail class, ask
/// the band pass at once and count it in the party's survival tracking, so IsFollower answers TRUE, its floaty shows no
/// plot icon and the selection stays as it was. [Add 0x00637560: 0x006375DB, 0x00637753, 0x00637760, 0x0063777C,
/// 0x00637786, 0x006377AD; IsInParty 0x00631830]
#[test]
fn a_creature_joining_the_active_party_takes_the_partys_group_and_is_made_active() {
    for (case, number) in [("ACTIVE", ACTIVE), ("LOCKED_ACTIVE", LOCKED_ACTIVE)] {
        let (mut w, hero) = hero_alone();
        let c = stranger(&mut w, "c");
        w.get_mut(c).unwrap().state.insert("group", OTHER_GROUP);
        w.get_mut(c)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, SURVIVAL_RANK_2);
        crate::test_support::set_health(&mut w, c, 5.0);
        crate::world::state::object::set_object_active(&mut w, c, false);
        assert_eq!(lod(&w, c), LOD_CLASS_CONSTRUCTED);
        assert_eq!(crate::game::combat::perception::survival(&w).rank, 0);
        let icon = |w: &World| crate::gui::floaty_stats::plot_icon(true, true, in_party(w, c), true, false);
        assert_eq!(icon(&w), "PlotDestination");
        w.band_pass_due = false;
        set_state(&mut w, c, number);
        assert_eq!(members(&w), [hero, c], "{case}");
        assert_eq!(ask(&mut w, GET_GROUP_ID, c), 0, "{case}");
        assert!(w.get(c).unwrap().is_active(), "{case}");
        assert_eq!(ai_level(&w, c), AI_MEMBER, "{case}");
        assert_eq!(lod(&w, c), LOD_CLASS_PARTY, "{case}");
        assert!(w.band_pass_due, "{case}");
        assert_eq!(crate::game::combat::perception::survival(&w).rank, 2, "{case}");
        assert_eq!(icon(&w), "", "{case}");
        assert_eq!(ask(&mut w, IS_FOLLOWER, c), 1, "{case}");
        assert_eq!(selection(&w), [hero], "{case}");
    }
}

/// When a pool member is given state 1, 2, 3, 5 or 7, the party shall immediately rewrite its record's state alone: its
/// sub-state, lock, follow byte, place in the pool, tactics and party data stay as they were. [AddToPool 0x0063A020:
/// 0x0063A194..0x0063A1A8; EnsurePartyData 0x0071CD0C]
#[test]
fn a_pool_member_given_another_state_keeps_the_rest_of_its_record() {
    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", AVAILABLE);
    let b = follower(&mut w, "b", AVAILABLE);
    call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(a), I(4)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(a), I(1)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(a), I(0)]);
    PartyTactics::of_mut(&mut w, a).unwrap().set_row_count(9);
    w.interface.quickbars.get_mut(&a).unwrap().current = 3;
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
        assert_eq!(w.interface.quickbars[&a].current, 3, "{case}: party data kept");
    }
}

/// When a creature that has party data joins the pool, the party shall immediately give it the party's auto-level
/// default unless its own is forced (2); a creature with no party data yet keeps none. [AddToPool 0x0063A020:
/// 0x0063A0A4, 0x0063A0C1; SetAutoLevelUp 0x00719B10]
#[test]
fn a_creature_joining_the_pool_takes_the_auto_level_default() {
    let (mut w, _) = hero_alone();
    w.party_state.auto_level_default = true;
    let [fresh, with_data, forced] = ["a", "b", "c"].map(|t| stranger(&mut w, t));
    for o in [with_data, forced] {
        w.interface.quickbars.entry(o).or_default();
    }
    w.interface.auto_level_up.insert(with_data, 0);
    w.interface.auto_level_up.insert(forced, 2);
    for o in [fresh, with_data, forced] {
        set_state(&mut w, o, AVAILABLE);
    }
    // (case, creature, its auto level-up after)
    for (case, o, after) in [
        ("no party data", fresh, 0),
        ("party data", with_data, 1),
        ("forced", forced, 2),
    ] {
        assert_eq!(w.interface.auto_level_up.get(&o).copied().unwrap_or(0), after, "{case}");
    }
}

/// When a creature of rank 1 joins the pool, the party shall immediately take its name as the hero's; when another
/// creature tagged gen00fl_dog joins, the party shall take its name as the dog's; a creature of rank 1 so tagged names
/// the hero alone. [AddToPool 0x0063A020: 0x0063A14D, SetHero 0x00630240, 0x0063A15E, 0x0063A172]
#[test]
fn a_creature_joining_the_pool_names_the_hero_or_the_dog() {
    // (case, tag, rank, name, the hero's name after, the dog's name after)
    let cases: [(&str, &str, i32, &str, &str, &str); 4] = [
        ("rank 2", "b", 2, "Other", "", ""),
        ("another follower", "gen00fl_alistair", 2, "Alistair", "", ""),
        ("the dog", "gen00fl_dog", 2, "Barkspawn", "", "Barkspawn"),
        ("rank 1", "a", 1, "Star", "Star", ""),
    ];
    for (case, tag, r, name, first, dog) in cases {
        let (mut w, _) = hero_alone();
        let c = stranger(&mut w, tag);
        w.get_mut(c).unwrap().strings.insert("name", name.to_string());
        rank(&mut w, c, r);
        set_state(&mut w, c, AVAILABLE);
        assert_eq!(
            (w.party_state.names.first.as_str(), w.party_state.names.dog.as_str()),
            (first, dog),
            "{case}"
        );
    }
    let (mut w, _) = hero_alone();
    let dog = stranger(&mut w, "gen00fl_dog");
    w.get_mut(dog).unwrap().strings.insert("name", "Rex".to_string());
    rank(&mut w, dog, 1);
    set_state(&mut w, dog, AVAILABLE);
    assert_eq!(
        (w.party_state.names.first.as_str(), w.party_state.names.dog.as_str()),
        ("Rex", "")
    );
}

// Benching and leaving.

/// When SetFollowerState gives an active member that is not the sole one state 2, 3 or 5, the party shall immediately
/// take it out of the active list, the others keeping their order, keep it in the pool with that state, its tactics
/// and its group, clear its level-up mark, give it its AI level again, file it under the class of those that left with
/// no unavailable levels, and leave the selection, so IsFollower answers FALSE; given ACTIVE again it joins by the join
/// rule. [SetFollowerState 0x0063B9A0, Remove 0x006377E0: 0x00637828, 0x0063783A, 0x006378F8, 0x0063790F..0x0063791A]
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
        w.get_mut(a).unwrap().unavailable_levels = 3;
        w.interface.level_up_notices.clear();
        assert_eq!(ai_level(&w, a), AI_MEMBER);
        set_state(&mut w, a, number);
        assert_eq!(members(&w), [hero, b], "{case}");
        assert_eq!(pool(&w), [hero, a, b], "{case}");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, a), number, "{case}");
        assert_eq!(ask(&mut w, IS_FOLLOWER, a), 0, "{case}");
        assert_eq!(tactics_of(&w, a), kept, "{case}");
        assert_eq!(ask(&mut w, GET_GROUP_ID, a), 0, "{case}: the group stays");
        assert_eq!(w.interface.level_up_notices, [(a, false)], "{case}");
        assert_eq!(ai_level(&w, a), 1, "{case}: the area's base level");
        assert_eq!(
            (lod(&w, a), w.get(a).unwrap().unavailable_levels),
            (LOD_CLASS_LEFT, 0),
            "{case}"
        );
        assert_eq!(selection(&w), [hero], "{case}");
    }
    // The hero too: out of the active party, in the pool; back at the head.
    let (mut w, hero, a, b) = hero_a_b();
    set_state(&mut w, hero, UNAVAILABLE);
    assert_eq!((members(&w), pool(&w)), (vec![a, b], vec![hero, a, b]));
    set_state(&mut w, hero, ACTIVE);
    assert_eq!(members(&w), [hero, a, b]);
}

/// When SetFollowerState gives a creature outside the active party state 2, 3 or 5, the party shall immediately put it
/// in the pool with that state, last, and change nothing else: the active party, the selection and every level-up mark
/// stay. [Remove 0x006377E0 answering true at 0x006377F8, AddToPool 0x0063A020]
#[test]
fn benching_a_creature_outside_the_active_party_puts_it_in_the_pool_alone() {
    for (case, number) in [
        ("AVAILABLE", AVAILABLE),
        ("UNAVAILABLE", UNAVAILABLE),
        ("SUSPENDED", SUSPENDED),
    ] {
        let (mut w, hero, f) = hero_and_follower();
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        w.interface.level_up_notices.clear();
        set_follower_state(&mut w, g, number);
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, g), number, "{case}");
        assert_eq!(pool(&w), [hero, f, g], "{case}");
        assert_eq!(members(&w), [hero, f], "{case}");
        assert_eq!(selection(&w), [hero], "{case}");
        assert!(w.interface.level_up_notices.is_empty(), "{case}");
    }
}

/// When SetFollowerState gives a pool member state 0 (or RemoveFromParty removes it), and neither refusal holds, the
/// party shall immediately take it out of the active party and the pool, the others keeping their order, erase its
/// record, delete its tactics, drop its party data (bars, item abilities, auto level-up) and give it an empty backpack
/// of its own, the party keeping the money, so GetFollowerState answers 0 and GetNumTactics 0; the abilities it holds
/// stay; joining again it gets new tactics and party data made afresh. [RemoveFromPartyPool 0x0063B8B0: 0x0063B92E,
/// 0x0063B93E, DestroyTactics 0x006A3710, CreateBackpack 0x006A29A0, UnregisterAttributes 0x00719B70; EnsurePartyData
/// 0x0071CCD0, LoadHeroicDefinitions 0x007966D0; ScriptCommand::REMOVEFROMPARTY 0x0065E5C0]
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
        w.get_mut(f).unwrap().state.insert(crate::game::items::money::MONEY, 50);
        set_state(&mut w, f, before);
        let c = follower(&mut w, "c", AVAILABLE);
        PartyTactics::restore(&mut w, f, &used_tactics());
        w.get_mut(f)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, 5);
        w.interface.auto_level_up.insert(f, 1);
        w.party_state.item_abilities.insert(f, Vec::new());
        w.interface.quickbars.get_mut(&f).unwrap().current = 3;
        w.store_property(f, HEROIC, crate::world::properties::BASE, 7.0);
        if by_command {
            call(&mut w, hero, REMOVE_FROM_PARTY, &[O(f)]);
        } else {
            set_state(&mut w, f, 0);
        }
        assert_eq!((members(&w), pool(&w)), (vec![hero], vec![hero, a, c]), "{case}");
        assert_eq!(record(&w, f), None, "{case}");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, f), 0, "{case}");
        assert_eq!(tactics_of(&w, f), None, "{case}");
        assert_eq!(call(&mut w, f, GET_NUM_TACTICS, &[O(f)]), [I(0)], "{case}");
        assert!(!w.interface.quickbars.contains_key(&f), "{case}");
        assert!(!w.interface.auto_level_up.contains_key(&f), "{case}");
        assert!(!w.party_state.item_abilities.contains_key(&f), "{case}");
        assert!(w.get(f).unwrap().abilities.holds(5), "{case}");
        assert_eq!((w.pack_of(f), w.money(f), w.money(party)), (f, 0, 50), "{case}");
        assert!(w.get(f).unwrap().inventory.is_empty(), "{case}");
        set_state(&mut w, f, ACTIVE);
        assert_eq!(
            tactics_of(&w, f),
            Some(PartyTactics::new(f).record()),
            "{case}: new tactics"
        );
        let fresh = crate::gui::quickbar::Quickbar::default().current;
        assert_eq!(w.interface.quickbars[&f].current, fresh, "{case}: party data afresh");
        assert_ne!(w.property(f, HEROIC, crate::world::properties::BASE), 7.0, "{case}");
    }
    // The hero is left be by RemoveFromParty.
    let (mut w, hero) = hero_alone();
    call(&mut w, hero, REMOVE_FROM_PARTY, &[O(hero)]);
    assert_eq!((members(&w), pool(&w)), (vec![hero], vec![hero]));
}

/// If SetFollowerState gives state 0 to a creature of rank 1 (the hero or another) or to the pool's last member, then
/// the party shall immediately keep it in the pool with its record, state and party data as they were, taking it out of
/// the active party only where others are active, so GetFollowerState can answer ACTIVE where IsFollower answers FALSE;
/// given 0, a creature outside the pool shall change nothing. [RemoveFromPartyPool 0x0063B8B0: 0x0063B8D2, 0x0063B905,
/// 0x0063B90E]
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
    assert!(w.interface.quickbars.contains_key(&hero));

    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", AVAILABLE);
    rank(&mut w, a, 1);
    set_state(&mut w, a, 0);
    assert_eq!(pool(&w), [hero, a], "any rank 1");
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, a), AVAILABLE);
    assert!(w.interface.quickbars.contains_key(&a));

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
    assert_eq!(
        (members(&w), pool(&w)),
        (vec![hero, f], vec![hero, f]),
        "outside the pool"
    );
    assert_eq!((record(&w, g), tactics_of(&w, g)), (None, None));
}

/// If SetFollowerState gives the active party's sole member state 0, 2, 3 or 5, then the party shall immediately change
/// nothing: it stays the sole member, selected, filed as a member, with its state, tactics and level-up mark. [Remove
/// 0x006377E0: 0x00637805..0x0063781D; SetFollowerState 0x0063B9C2, 0x0063B9FA]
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
        assert_ne!(kept, Some(PartyTactics::new(f).record()), "fixture: tactics of its own");
        w.interface.level_up_notices.clear();
        set_follower_state(&mut w, f, number);
        assert_eq!((members(&w), pool(&w)), (vec![f], vec![hero, f]), "{case}");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, f), ACTIVE, "{case}");
        assert_eq!(selection(&w), [f], "{case}");
        assert_eq!(lod(&w, f), LOD_CLASS_PARTY, "{case}");
        assert_eq!(tactics_of(&w, f), kept, "{case}");
        assert!(w.interface.level_up_notices.is_empty(), "{case}");

        let (mut w, hero) = hero_alone();
        set_state(&mut w, hero, number);
        assert_eq!(members(&w), [hero], "{case}: the hero alone");
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, hero), ACTIVE, "{case}: the hero alone");
    }
}

/// If SetFollowerState is given 4, 6, a number above 7 or below 0, or an object that is no creature, then the party
/// shall immediately change nothing, for a member and a stranger alike. [SetFollowerState 0x0063B9A0: 0x0063B9AB,
/// 0x0063BA06; Add 0x00637560 at 0x0063757E]
#[test]
fn other_numbers_and_other_objects_change_nothing() {
    for number in [4, 6, 8, 100, -1] {
        let (mut w, hero) = hero_alone();
        let c = follower(&mut w, "c", AVAILABLE);
        let s = stranger(&mut w, "s");
        set_state(&mut w, c, number);
        set_state(&mut w, s, number);
        assert_eq!((members(&w), pool(&w)), (vec![hero], vec![hero, c]), "{number}");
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
    assert_eq!((members(&w), pool(&w)), (vec![hero], vec![hero]), "a placeable");
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, chest), 0);
}

/// When a non-party follower is given ACTIVE, the party shall immediately put it in the pool with state ACTIVE and
/// never in the active party, its group left as it was, so IsFollower answers FALSE, before and after it leaves the
/// non-party list. [Add 0x00637560 refusing at 0x006375AB; IsInParty 0x00631830; IsNonPartyFollower 0x00631870]
#[test]
fn a_non_party_follower_given_active_is_in_the_pool_alone() {
    let (mut w, hero) = hero_alone();
    let c = stranger(&mut w, "c");
    assert!(add_non_party_follower(&mut w, c));
    w.get_mut(c).unwrap().state.insert("group", OTHER_GROUP);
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

/// When a creature joins the active party, the party shall immediately list it at the head for rank 1 or the leader, at
/// the end for rank 0 (or none set), and else before the first member of a higher rank (an unsigned byte; an equal one
/// is not higher), passing over a listed id with no creature; one in the list already is refused, listed once where it
/// was, its group as it was. [Add 0x00637560: 0x00637590, 0x006375E3, 0x006375F5, 0x006375FE, 0x00637618..0x0063765A,
/// 0x00637643; InitMembers 0x006B4070]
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
    w.get_mut(a).unwrap().state.insert("group", OTHER_GROUP);
    set_state(&mut w, a, ACTIVE);
    assert_eq!(members(&w), [hero, a, b], "listed once, in its place");
    assert_eq!(ask(&mut w, GET_GROUP_ID, a), OTHER_GROUP, "refused before its group");
    set_state(&mut w, a, AVAILABLE);
    set_state(&mut w, a, ACTIVE);
    assert_eq!(members(&w), [hero, b, a], "joining again goes by the rule");
}

/// When the first creature joins an empty active party, the party shall immediately make it the leader and the whole
/// selection, so the controlled creature; one joining a party with a member shall change neither. [Add 0x00637560:
/// 0x0063769E, 0x006376B3, 0x006376BB]
#[test]
fn the_first_to_join_an_empty_party_leads_and_is_selected() {
    let (mut w, _) = hero_alone();
    w.create_party();
    assert!(members(&w).is_empty());
    let c = follower(&mut w, "c", ACTIVE);
    assert_eq!((leader(&w), selection(&w), controlled(&w)), (c, vec![c], c));
    let d = follower(&mut w, "d", ACTIVE);
    assert_eq!((leader(&w), selection(&w), members(&w)), (c, vec![c], vec![c, d]));
}

/// When the controlled creature leaves the active party, the party shall immediately make the selection the active
/// list's head as it then stands (not the hero or the leader by right; living or not), which takes control at the
/// controlled AI level; when a selected creature that is not controlled leaves, the party shall take it out of the
/// selection and keep control; a selection without it is left whole. [Remove 0x006377E0: 0x00637853..0x00637882,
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
    assert_eq!((selection(&w), controlled(&w)), (vec![b], b), "the list's head");

    let (mut w, hero) = hero_alone();
    let a = follower(&mut w, "a", ACTIVE);
    set_selection(&mut w, a, false);
    w.set_dead_for_test(hero, true);
    set_state(&mut w, a, AVAILABLE);
    assert_eq!((selection(&w), controlled(&w)), (vec![hero], hero), "living or not");

    // (case, whether `a` is selected beside the hero)
    for (case, a_selected) in [("selected", true), ("not selected", false)] {
        let (mut w, hero, a, b) = hero_a_b();
        let other = if a_selected { a } else { b };
        assert!(set_selection_list(&mut w, &[hero, other], true));
        set_state(&mut w, a, AVAILABLE);
        let after = if a_selected { vec![hero] } else { vec![hero, b] };
        assert_eq!(selection(&w), after, "{case}");
        assert_eq!(controlled(&w), hero, "{case}");
    }
}

// The leader.

/// When SetPartyLeader (or a load's leader) names a creature, the party shall immediately make it the leader, in the
/// active party or not, and, where it is in the active list and not first, move it to the head once, the creature it
/// displaced keeping the place after it and later joins and leaves acting on that list; one outside the active party is
/// not added; the selection does not change, a switch of control does not change the leader and the leader leaving
/// stays the leader; if the id names no creature, then nothing changes. [ForScript_SetPartyLeader 0x00636180:
/// 0x00636199, 0x006361AF, 0x006361EE, 0x00636214..0x0063622D; SetPartyLeader 0x0066135A; Load 0x00637EDD; SetSelection
/// 0x006368F0]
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
    assert_eq!(controlled(&w), hero, "the selection stays");
    for o in [pooled, out] {
        for_script_set_party_leader(&mut w, o);
        assert_eq!((leader(&w), members(&w)), (o, vec![c, b, hero, a]), "not added: {o}");
    }
    for_script_set_party_leader(&mut w, c);
    let late = follower(&mut w, "late", ACTIVE);
    assert_eq!(members(&w), [c, b, hero, a, late], "a later join by the rule");
    set_selection(&mut w, a, false);
    assert_eq!(ask_object(&mut w, GET_PARTY_LEADER), c, "control switched");
    set_state(&mut w, c, AVAILABLE);
    assert_eq!(
        (members(&w), leader(&w)),
        (vec![b, hero, a, late], c),
        "the leader leaving stays the leader"
    );

    let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
    let (before, talk) = (members(&w), w.party_state.talk_female);
    for o in [thing, OBJECT_INVALID, 9999] {
        for_script_set_party_leader(&mut w, o);
        restore_selected(&mut w, OBJECT_INVALID, o);
        assert_eq!(
            (leader(&w), members(&w), w.party_state.talk_female),
            (c, before.clone(), talk),
            "{o}"
        );
    }

    let (mut w, hero, a, b) = hero_a_b();
    restore_selected(&mut w, OBJECT_INVALID, b);
    assert_eq!(
        (leader(&w), members(&w), selection(&w)),
        (b, vec![b, hero, a], vec![hero]),
        "a load's leader"
    );
}

/// When SetPartyLeader (or a load's leader) names a creature, the party shall immediately order the talk tables by its
/// gender: female for a creature of gender 2, male for any other or none, whether it leads the active party or not.
/// [ForScript_SetPartyLeader 0x00636180: 0x006361B7, CTlkTable::SetGender 0x006361D5]
#[test]
fn set_party_leader_orders_the_talk_tables_by_the_leaders_gender() {
    let (mut w, hero) = hero_alone();
    let woman = follower(&mut w, "w", ACTIVE);
    w.get_mut(woman)
        .unwrap()
        .state
        .insert("gender", crate::gui::portrait::GENDER_FEMALE);
    let man = stranger(&mut w, "m");
    w.get_mut(man).unwrap().state.insert("gender", 1);
    let unset = stranger(&mut w, "u");
    assert_eq!(w.party_state.talk_female, None, "the hero's, until named");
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
        assert_eq!(w.party_state.talk_female, Some(female), "{case}");
    }
}

// What scripts read.

/// When a script asks GetFollowerState of an id, the party shall immediately answer the state its record holds (the
/// hero's ACTIVE from its making until another is set), or 0 for an id with no record (a creature never given a state
/// or taken out with 0, a placeable, an id with no object), and change nothing. [ForScript_GetFollowerState 0x00632810:
/// 0x0063284F, 0x00632863; GetFollowerState 0x0065E670; RestoreState 0x006A8AC0]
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
        let lists = (members(&w), pool(&w));
        assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, o), answer, "{case}");
        assert_eq!((members(&w), pool(&w)), lists, "{case}: asking changes nothing");
    }
    assert_eq!(ask(&mut w, GET_FOLLOWER_STATE, OBJECT_INVALID), 0);
}

/// When a script asks IsFollower of an id, the party shall immediately answer TRUE exactly for a creature in the active
/// list (state ACTIVE or LOCKED_ACTIVE, the hero from its making) and FALSE for any other (a creature never a follower,
/// one benched or taken out, a non-party follower given ACTIVE, an id with no object); the creature's own
/// IsActivePartyMember answers alike. [IsFollower 0x00660CF0, IsInParty 0x00631830, IsActivePartyMember 0x006A2CE0]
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

/// If there is no party, then GetFollowerState and IsFollower shall immediately answer 0 for every id,
/// AddNonPartyFollower shall answer 0 and list nothing, the creature's party and the camera's active members shall be
/// none, and a creature destroyed shall leave control and every level-up mark as they were; a party with no member is
/// still the party. [GetFollowerState 0x0065E6AF, IsFollower 0x00660D20, AddNonPartyFollower 0x006613A0, GetParty
/// 0x006A2CC0, IsActivePartyMember 0x006A2CEA, CollectActivePartyMembers 0x00770EC6, ~CCCreature 0x006BB109]
#[test]
fn without_a_party_nothing_is_a_member() {
    let (mut w, hero, a, b) = hero_a_b();
    set_follower_state(&mut w, a, AVAILABLE);
    let dog = w.add(ObjectType::Creature, "dog", "", w.get(hero).unwrap().area, Vec3::ZERO);
    w.get_mut(dog).unwrap().active = false;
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
    assert!(!is_non_party_follower(&w, dog) && !w.get(dog).unwrap().is_active());
    assert!(collect_active_party_members(&w).is_empty());
    w.interface.level_up_notices.clear();
    w.destroy(b);
    assert_eq!(controlled(&w), b, "nothing taken out");
    assert!(w.interface.level_up_notices.is_empty());

    let (mut w, _) = hero_alone();
    w.create_party();
    assert_eq!(get_party(&w), Some(w.party()), "a party with no member");
    assert!(pool(&w).is_empty() && collect_active_party_members(&w).is_empty());
}

/// When a script runs GetFollowerState, IsFollower or AddNonPartyFollower, the command shall immediately pop one object
/// and push one int over the cells beneath, with a party or not; if the pop finds no cell or an int, then it shall fail
/// with an error, push nothing and list nothing. [GetFollowerState 0x0065E687, 0x0065E6C4; IsFollower 0x00660CFF,
/// 0x00660D3C; AddNonPartyFollower 0x00661387..0x006613BE]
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
    assert_eq!(w.party_state.membership.non_party(), [dog]);
    for command in [GET_FOLLOWER_STATE, IS_FOLLOWER, ADD_NON_PARTY_FOLLOWER] {
        let (r, stack) = run_on(&mut w, command, &[], 1);
        assert!(r.is_err() && stack.is_empty(), "{command}: an empty stack");
        assert!(
            run_on(&mut w, command, &[I(dog as i32)], 1).0.is_err(),
            "{command}: an int"
        );
    }
    assert_eq!(
        w.party_state.membership.non_party(),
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

/// When creatures are first given a state, the party shall immediately list them in the pool in that order, each once
/// however often its state changes after, keeping its place; one taken out with 0 leaves the pool, and given a state
/// again is appended. [AddToPool 0x0063A020 at 0x0063A08B, GetPartyPoolCount 0x0062F9B0, RemoveFromPartyPool
/// 0x0063B92E]
#[test]
fn the_pool_keeps_the_order_of_first_states() {
    let (mut w, hero) = hero_alone();
    let [first, second, third] = ["a", "b", "c"].map(|t| stranger(&mut w, t));
    let _outsider = stranger(&mut w, "d");
    // (case, creature, state, the pool after)
    let cases: [(&str, u32, i32, Vec<u32>); 7] = [
        ("first state", second, AVAILABLE, vec![hero, second]),
        ("a later first state", first, ACTIVE, vec![hero, second, first]),
        ("another", third, SUSPENDED, vec![hero, second, first, third]),
        (
            "a later state keeps the place",
            second,
            ACTIVE,
            vec![hero, second, first, third],
        ),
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

/// When AddNonPartyFollower names a creature in neither the non-party list nor the pool, the party shall immediately
/// append it to the list, answer TRUE, give it the party's level-of-detail class and its AI level, make it active if it
/// is not, and ask the band pass at once, without putting it in the pool; if the creature is listed already, is in the
/// pool (the hero among them) or is no creature, then it shall answer FALSE and change nothing of it or the list.
/// [ForScript_AddNonPartyFollower 0x006342E0: 0x006342F8, 0x00634314, 0x0063432F, 0x00634338, 0x00634347, 0x00634352,
/// 0x0063436E, 0x00634378; LoadFromStruct 0x006BEB09]
#[test]
fn add_non_party_follower_lists_a_creature_outside_the_pool() {
    let (mut w, hero) = hero_alone();
    let [a, b] = ["a", "b"].map(|t| stranger(&mut w, t));
    w.get_mut(a).unwrap().active = false;
    w.get_mut(a).unwrap().lod_class = LOD_CLASS_LEFT;
    w.get_mut(a).unwrap().state.remove("ai_level");
    w.band_pass_due = false;
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(b)]), [I(1)]);
    assert!(w.band_pass_due);
    assert!(add_non_party_follower(&mut w, a));
    assert_eq!(w.party_state.membership.non_party(), [b, a]);
    for o in [a, b] {
        let c = w.get(o).unwrap();
        assert!(
            c.is_active() && c.lod_class == LOD_CLASS_PARTY && c.state.contains_key("ai_level"),
            "{o}"
        );
        assert!(!pool(&w).contains(&o) && is_non_party_follower(&w, o));
    }

    let f = follower(&mut w, "f", AVAILABLE);
    w.get_mut(f).unwrap().active = false;
    let class = lod(&w, f);
    let area = w.get(hero).unwrap().area;
    let thing = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
    w.band_pass_due = false;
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
        assert!(!add_non_party_follower(&mut w, o), "{case}");
    }
    assert_eq!(w.party_state.membership.non_party(), [b, a]);
    for (_, o) in refused.into_iter().skip(1) {
        assert!(!is_non_party_follower(&w, o), "{o}");
    }
    assert!(!w.band_pass_due);
    assert!(!w.get(f).unwrap().is_active() && lod(&w, f) == class);
}

/// When RemoveNonPartyFollower names a creature in the non-party list, the party shall immediately take it out, the
/// others keeping their order, file it under the class of those that left with no unavailable levels and choose its AI
/// level again, leaving it active; for a creature not listed it shall change nothing; the command pushes nothing.
/// [ForScript_RemoveNonPartyFollower 0x00631E00: 0x00631E19, 0x00631E3B, 0x00631E60, 0x00631E79, 0x00631E80;
/// RemoveNonPartyFollower 0x0066141F]
#[test]
fn remove_non_party_follower_takes_a_listed_creature_out() {
    let (mut w, hero, dogs) = non_party_followers(3);
    let dog = dogs[1];
    w.get_mut(dog).unwrap().unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
    w.get_mut(dog)
        .unwrap()
        .creature
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    let held = ai_level(&w, dog);
    assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(dog)]).is_empty());
    assert_eq!(w.party_state.membership.non_party(), [dogs[0], dogs[2]]);
    assert!(!is_non_party_follower(&w, dog));
    let c = w.get(dog).unwrap();
    assert_eq!(
        (c.lod_class, c.unavailable_levels, c.is_active()),
        (LOD_CLASS_LEFT, 0, true)
    );
    let chosen = crate::ai::ai_level::chosen_ai_level(&w, dog);
    assert_ne!(held, chosen, "fixture: the level held is stale");
    assert_eq!(ai_level(&w, dog), chosen);

    let outsider = w.add(ObjectType::Creature, "outsider", "", w.module(), Vec3::ZERO);
    for o in [outsider, dog] {
        {
            let c = w.get_mut(o).unwrap();
            c.lod_class = LOD_CLASS_PARTY;
            c.unavailable_levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
            c.creature
                .combat
                .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        }
        let held = ai_level(&w, o);
        assert!(call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(o)]).is_empty());
        let c = w.get(o).unwrap();
        let levels = crate::rendering::model_lod_level::forced_unavailable_levels(2);
        assert_eq!(
            (c.lod_class, c.unavailable_levels),
            (LOD_CLASS_PARTY, levels),
            "not listed: {o}"
        );
        assert_eq!(ai_level(&w, o), held, "not listed: {o}");
        assert_eq!(w.party_state.membership.non_party(), [dogs[0], dogs[2]]);
    }
}

/// When an area is unloaded, the party shall immediately take its non-party followers out of the list with it, they
/// never being in the pool that travels. [RemovePartyFromArea 0x006C8720, PlaceParty 0x006C73C0, AddNonPartyFollower
/// 0x006342E0]
#[test]
fn a_non_party_follower_stays_with_its_area() {
    let (mut w, hero) = hero_alone();
    let dog = stranger(&mut w, "dog");
    assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(dog)]), [I(1)]);
    assert!(!crate::game::party::membership::travelling(&w).contains(&dog));
    w.unload(&[dog]);
    assert!(w.party_state.membership.non_party().is_empty());
}

// A creature destroyed.

/// When a creature is destroyed while there is a party, the party shall immediately take it out of the active party and
/// the pool with neither refusal (the sole member too), clear its level-up mark if it was active, take it out of the
/// selection and, if it was controlled, make the selection the active list's head, or empty, the controlled id then
/// staying its own; its party data goes and it holds no AI level after. [~CCCreature 0x006BAFE0: 0x006BB114,
/// 0x006BB120, 0x006BB131, ClearAILevel 0x0064B240; Remove 0x006377E0; RemoveFromPartyPool 0x0063B8B0;
/// CCPlayer::SetControlled 0x0069D554]
#[test]
fn a_destroyed_creature_leaves_the_party_by_force() {
    let (mut w, hero, a, b) = hero_a_b();
    set_selection(&mut w, a, false);
    w.interface.level_up_notices.clear();
    let gone = w.destroy(a).unwrap();
    assert_eq!(
        (selection(&w), controlled(&w), members(&w)),
        (vec![hero], hero, vec![hero, b]),
        "the controlled one"
    );
    assert!(!pool(&w).contains(&a));
    assert_eq!(w.interface.level_up_notices, [(a, false)]);
    assert_eq!(gone.state.get("ai_level"), Some(&-1));
    assert!((0..=4).all(|level| !w.slice.list(level).contains(&a)));

    let (mut w, hero, a, _) = hero_a_b();
    assert!(set_selection_list(&mut w, &[hero, a], true));
    w.destroy(a);
    assert_eq!((selection(&w), controlled(&w)), (vec![hero], hero), "a selected one");

    let (mut w, _, f) = sole_follower();
    w.destroy(f);
    assert!(members(&w).is_empty() && selection(&w).is_empty(), "the sole member");
    assert_eq!(controlled(&w), f);

    let (mut w, hero) = hero_alone();
    let f = follower(&mut w, "f", AVAILABLE);
    w.party_state.item_abilities.insert(f, Vec::new());
    w.interface.auto_level_up.insert(f, 1);
    w.interface.level_up_notices.clear();
    w.destroy(f);
    assert!(!pool(&w).contains(&f) && members(&w) == [hero], "a benched one");
    assert!(!w.party_state.item_abilities.contains_key(&f) && !w.interface.auto_level_up.contains_key(&f));
    assert!(w.interface.level_up_notices.is_empty());
}

// The save and the load.

/// When a game is saved, the save shall immediately hold the pool as creatures, the active party first in its order
/// (the leader where SetPartyLeader moved it), then the pool's others in their order, each once and the hero in
/// neither; the leader; the controlled creature, or OBJECT_INVALID with none; the lines seen in the order spoken; the
/// options as they stand; the stored items by item id; and the new items, the backpack's then the plot items'.
/// [WriteToSave 0x006343A0: 0x00634481, 0x006344A0, 0x00634553, 0x0063457D, 0x0063460B, 0x0063463A, 0x00634700,
/// 0x0063473A..0x00634885, 0x00634A86, 0x00634BAE, 0x00634C70; GetControlledCreatureId 0x005D5CAE]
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
    w.party_state.selection.put(&[]);
    assert_eq!(write_to_save(&w).selected, OBJECT_INVALID, "none controlled");

    w.lines_spoken = vec![30, 10, 20];
    w.party_state.auto_level_default = true;
    w.party_state.quickbar_locked = false;
    w.party_state.hold = true;
    w.party_state.run = false;
    w.party_state.quickbar_expand = 40.0;
    w.interface.party_picker = 1;
    w.party_state.backpack_sort = 2;
    for (item, slot, weapon_set) in [(30, 3, 0), (10, 1, 1), (20, 2, 0)] {
        let stored = crate::game::party::stored_items::StoredItem {
            owner: hero,
            slot,
            weapon_set,
        };
        w.party_state.stored_items.insert(item, stored);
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
    let [plot, first, old, second, old_plot] = {
        let mut f = Functions::new(&mut w);
        ["plot", "first", "old", "second", "old_plot"].map(|resref| {
            let item = crate::game::items::saved::SavedItem {
                resref: resref.into(),
                stack: 1,
                ..Default::default()
            };
            crate::game::items::saved::restore_item(&mut f, party, &item, crate::game::items::saved::Holding::Pack)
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
        let data = w.get_mut(id).unwrap().item.as_mut().unwrap();
        data.plot = is_plot;
        data.newly_acquired = new;
    }
    assert_eq!(write_to_save(&w).new_items, [first, second, plot]);
}

/// When a game is loaded, the party shall immediately join each creature read by its saved state in the file's order
/// through SetFollowerState (a state of 0 joins nothing), so the active order is the join rule's, not the order saved;
/// a creature saved ACTIVE or LOCKED_ACTIVE shall be active whatever active flag it was saved with; then the saved
/// leader is set through SetPartyLeader, and once the party is placed the selection is the saved controlled creature
/// alone, or the joins' selection where none was saved. [Load 0x00637D50: 0x00637EB8..0x00637F0D; LoadFromStruct
/// 0x006BE980: 0x006BEA63..0x006BEA74; RestoreSelection 0x00638560]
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
    assert_eq!((leader(&w), selection(&w)), (c, vec![a]));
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

/// When the camera asks for the party's watched members, the party shall immediately answer the active list in its
/// order, each with whether the selection holds it; none with no member. [CollectActivePartyMembers 0x00770E80:
/// 0x00770EE5, 0x00770F62]
#[test]
fn the_cameras_members_are_the_active_list_with_the_selected_marked() {
    let (mut w, hero, a, b) = hero_a_b();
    set_leader(&mut w, b);
    w.party_state.selection.put(&[b, hero]);
    assert_eq!(collect_active_party_members(&w), [(b, true), (hero, true), (a, false)]);
    w.party_state.selection.put(&[]);
    assert!(collect_active_party_members(&w).iter().all(|&(_, s)| !s));
}
