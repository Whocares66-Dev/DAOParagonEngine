//! The requirements of an item's ability: the use-ability command's item (found, reserved, released, ordered, cooled
//! under its tag), the abilities the party's pack gives and takes, and the interface's instances that hold them
//! (`CreatureAbilities::FindInstance` 0x0062AF90).

use super::*;
use crate::game::combat::CastRecord;
use crate::game::combat::ability::{
    RESULT_SUCCESS, ability_pending, animation_impact, check_use_why, find_ability_item, get_ability_gui_info,
    item_for_use, use_item,
};
use crate::game::combat::attack::FAILED;
use crate::game::commands::USE_ABILITY;
use crate::game::items::saved::{Holding, SavedItem};
use crate::game::party::item_abilities::has_ability_source;
use crate::game::party::membership::ACTIVE;
use crate::scripting::commands::names::UNEQUIP_ITEM;

/// [`ITEM_ROWS`] as the tables a test hands the game.
fn item_rows() -> TableRows {
    TableRows::default().with(&ITEM_ROWS).item("gen_im_qck_health_101", 3)
}

/// The poultice's pending step by `hero` from `item`, its script keeping the event and answering 1 where `allow`, else
/// 0.
fn item_pending(w: &mut World, hero: u32, item: u32, allow: bool) -> Result<(), i32> {
    /// The hero's own script.
    const HERO_CORE: &str = "hero_core";
    with_script(w, hero, HERO_CORE);
    let result = if allow { RESULT_SUCCESS } else { 0 };
    let mut scripts = Scripts::default().with(keeper(HERO_CORE, answer(result)));
    rule_in(w, &item_rows(), Some(&mut scripts), |f| {
        ability_pending(&mut f.game, hero, POULTICE, hero, item, Vec3::ZERO)
    })
}

/// abi_base with abilities `100 + t` of AbilityType t for t in 1..=5 (5 past the item type), and 100 with no type.
fn by_type() -> TableRows {
    (1..=5).fold(TableRows::default(), |rows, t| {
        rows.int(abi_base::ID, "AbilityType", of_type(t), t)
    })
}

/// The ability of AbilityType `kind` in [`by_type`].
fn of_type(kind: i32) -> i32 {
    100 + kind
}

/// The hero and an active follower (both in the pool, so with party data) and an available one (in the pool, not in the
/// active party), no event left.
fn item_party() -> (World, u32, u32, u32) {
    let (mut w, area) = world();
    crate::test_support::install_item_ability_types(&mut w);
    let hero = w.hero();
    let active = living(&mut w, area);
    let idle = living(&mut w, area);
    follower(&mut w, active, 1);
    follower(&mut w, idle, 2);
    told(&mut w);
    (w, hero, active, idle)
}

/// An item of [`ITEM_ABILITY`] tagged `tag` put in the party's backpack: UnequipItem (393) of an item no one holds
/// (0x006B7690) puts it there, and the party's `OnItemAdded` (0x006313A0) follows.
fn into_pack(w: &mut World, tag: &str) -> u32 {
    let hero = w.hero();
    let i = owned_item(w, OBJECT_INVALID, 1, ITEM_ABILITY, tag, None);
    assert_eq!(run_with(w, &use_rows(), hero, UNEQUIP_ITEM, &[O(hero), O(i)]), [I(1)]);
    i
}

/// HasAbility of the item ability on `c`, as a script reads it with the item ability's rows.
fn has_item_ability(w: &mut World, c: u32) -> bool {
    run_with(w, &use_rows(), c, HAS_ABILITY, &[O(c), I(ITEM_ABILITY)]) == [I(1)]
}

/// The ABILITY_ACQUIRED events queued, sorted by whom: (to whom, ints).
fn acquired(w: &mut World) -> Vec<(u32, Vec<i32>)> {
    let mut told = told_of(w, ABILITY_ACQUIRED);
    told.sort();
    told
}

/// `(c, [int 0, the item ability])` for each of `whom`, sorted, as [`acquired`] reads them.
fn each_told(whom: &[u32], int0: i32) -> Vec<(u32, Vec<i32>)> {
    let mut told: Vec<_> = whom.iter().map(|&c| (c, vec![int0, ITEM_ABILITY])).collect();
    told.sort();
    told
}

/// When an item ability's use reaches its pending step, the use-ability command shall immediately reserve the item for
/// the caster once, failing -1 for another's item or a stack reserved in full. [UseAbilityPending 0x007A83F0:
/// 0x007A85B7, 0x007A85BD, 0x007A85EC, IsActivePartyMember 0x006A2CE0 at 0x007A85F4, GetReservationCount 0x006A9600,
/// 0x007A861B, HasReservation 0x006AE360 at 0x007A8628, AddReservationIfAbsent 0x007A83C0 at 0x007A8640, the answer
/// read at 0x007A8649]
#[test]
fn an_item_abilitys_pending_step_reserves_its_item_once() {
    /// An id no object of the test's world has.
    const GONE: u32 = 0x7777;

    /// Whose the item is.
    #[derive(Clone, Copy, PartialEq)]
    enum Owner {
        Caster,
        Another,
        PartyActive,
        PartyNotMember,
        Gone,
    }
    /// Who already holds a reservation of a stack of one.
    #[derive(Clone, Copy, PartialEq)]
    enum Before {
        Nobody,
        Another,
        Caster,
    }
    struct Row {
        case: &'static str,
        owner: Owner,
        stack: i32,
        before: Before,
        times: usize,
        allow: bool,
        answer: Result<(), i32>,
        after: Option<Before>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the caster's own: reserved", owner: Owner::Caster, stack: 3, before: Before::Nobody, times: 1, allow: true, answer: Ok(()), after: Some(Before::Caster) },
        Row { case: "asked twice: reserved once", owner: Owner::Caster, stack: 3, before: Before::Nobody, times: 2, allow: true, answer: Ok(()), after: Some(Before::Caster) },
        Row { case: "another's item: refused, nothing reserved", owner: Owner::Another, stack: 3, before: Before::Nobody, times: 1, allow: true, answer: Err(FAILED), after: Some(Before::Nobody) },
        Row { case: "the party's, an active member", owner: Owner::PartyActive, stack: 3, before: Before::Nobody, times: 1, allow: true, answer: Ok(()), after: None },
        Row { case: "the party's, not a member", owner: Owner::PartyNotMember, stack: 3, before: Before::Nobody, times: 1, allow: true, answer: Err(FAILED), after: None },
        Row { case: "a stack of one reserved by another", owner: Owner::Caster, stack: 1, before: Before::Another, times: 1, allow: true, answer: Err(FAILED), after: Some(Before::Another) },
        Row { case: "a stack of one reserved by the caster", owner: Owner::Caster, stack: 1, before: Before::Caster, times: 1, allow: true, answer: Ok(()), after: Some(Before::Caster) },
        Row { case: "refused by the script: the reservation kept", owner: Owner::Caster, stack: 3, before: Before::Nobody, times: 1, allow: false, answer: Err(FAILED), after: Some(Before::Caster) },
        Row { case: "the item gone, allowed: no reservation, the script decides", owner: Owner::Gone, stack: 3, before: Before::Nobody, times: 1, allow: true, answer: Ok(()), after: None },
        Row { case: "the item gone, refused", owner: Owner::Gone, stack: 3, before: Before::Nobody, times: 1, allow: false, answer: Err(FAILED), after: None },
    ];
    for row in rows {
        let (mut w, hero, item) = poultice_scene(row.stack);
        let area = area_of(&w, hero);
        let other = creature(&mut w, area);
        let party = w.party();
        match row.owner {
            Owner::Caster | Owner::Gone => {}
            Owner::Another => owned_by(&mut w, item, other),
            Owner::PartyActive => {
                owned_by(&mut w, item, party);
                follower(&mut w, hero, ACTIVE);
            }
            Owner::PartyNotMember => owned_by(&mut w, item, party),
        }
        let who = |b: Before| match b {
            Before::Nobody => vec![],
            Before::Another => vec![other],
            Before::Caster => vec![hero],
        };
        reserved_for(&mut w, item, &who(row.before));
        let used = if row.owner == Owner::Gone { GONE } else { item };
        let mut answer = Ok(());
        for _ in 0..row.times {
            answer = item_pending(&mut w, hero, used, row.allow);
        }
        assert_eq!(answer, row.answer, "{}", row.case);
        if let Some(after) = row.after {
            assert_eq!(reservations(&w, item), who(after), "{}", row.case);
        }
    }
}

/// When an item is looked for by ability, the use-ability command shall immediately answer the backpack's first item of
/// the tag (no case), else, the exact flag clear, its first of the ability. [FindAbilityItem 0x006A6400:
/// 0x006A6411..0x006A641B, 0x006A6450, 0x006A645A, 0x006A6463, 0x006A646C..0x006A6473, 0x006A6487, 0x006A6489]
#[test]
fn an_ability_item_is_the_tags_match_else_the_first_of_the_ability() {
    struct Row {
        case: &'static str,
        carried: &'static [(&'static str, i32)],
        worn: bool,
        ability: i32,
        tag: &'static str,
        exact: bool,
        found: Option<usize>,
    }
    const P: i32 = POULTICE;
    const OTHER: i32 = POULTICE + 1;
    #[rustfmt::skip]
    let rows = [
        Row { case: "no tag: the first", carried: &[("first", P), ("second", P)], worn: false, ability: P, tag: "", exact: false, found: Some(0) },
        Row { case: "a tag without case over an earlier item", carried: &[("first", P), ("Second_Pot", P)], worn: false, ability: P, tag: "SECOND_pot", exact: false, found: Some(1) },
        Row { case: "no tag matching: the first", carried: &[("first", P), ("second", P)], worn: false, ability: P, tag: "none", exact: false, found: Some(0) },
        Row { case: "no tag matching, exact: none", carried: &[("first", P), ("second", P)], worn: false, ability: P, tag: "none", exact: true, found: None },
        Row { case: "exact: a match", carried: &[("first", P), ("second", P)], worn: false, ability: P, tag: "second", exact: true, found: Some(1) },
        Row { case: "exact, no tag: the first", carried: &[("first", P), ("second", P)], worn: false, ability: P, tag: "", exact: true, found: Some(0) },
        Row { case: "another ability, its tag matching: none", carried: &[("other", OTHER)], worn: false, ability: P, tag: "other", exact: false, found: None },
        Row { case: "another ability, no tag: none", carried: &[("other", OTHER)], worn: false, ability: P, tag: "", exact: false, found: None },
        Row { case: "that ability asked: found", carried: &[("other", OTHER)], worn: false, ability: OTHER, tag: "", exact: false, found: Some(0) },
        Row { case: "worn, not carried: none", carried: &[("first", P)], worn: true, ability: P, tag: "", exact: false, found: None },
    ];
    for row in rows {
        let (mut w, area) = world();
        let holder = creature(&mut w, area);
        let items: Vec<u32> = row
            .carried
            .iter()
            .map(|&(tag, ability)| ability_item(&mut w, holder, tag, ability))
            .collect();
        if row.worn {
            worn_instead(&mut w, holder, items[0]);
        }
        let found = find_ability_item(&w, holder, row.ability, row.tag, row.exact);
        assert_eq!(found, row.found.map(|i| items[i]), "{}", row.case);
    }
}

/// FindAbilityItem (0x006A6400) searches the backpack alone, even when the plot location has the exact tag.
#[test]
fn an_ability_item_in_the_plot_list_cannot_supply_a_quickslot() {
    let (mut w, area) = world();
    let holder = creature(&mut w, area);
    let plot = ability_item(&mut w, holder, "quest", POULTICE);
    w.item_mut(plot).unwrap().plot = true;
    let carried = ability_item(&mut w, holder, "ordinary", POULTICE);

    assert_eq!(find_ability_item(&w, holder, POULTICE, "quest", true), None);
    assert_eq!(find_ability_item(&w, holder, POULTICE, "quest", false), Some(carried));
}

/// When an item ability is used, the use-ability command shall immediately take a given item by its id, whoever holds
/// it, else the caster's backpack item found by ability and tag (no exact match asked). [UseAbilityStart 0x00743F50:
/// GetItemById at 0x0074413A; FindAbilityItem 0x006A6400 with its flag clear]
#[test]
fn an_item_abilitys_item_is_the_one_given_else_the_one_found() {
    /// What the use names: no item, the poultice, or the caster (not an item).
    #[derive(Clone, Copy)]
    enum Given {
        Nothing,
        Poultice,
        NotAnItem,
    }
    struct Row {
        case: &'static str,
        by_hero: bool,
        ability: i32,
        tag: &'static str,
        given: Given,
        found: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "no tag: the poultice", by_hero: true, ability: POULTICE, tag: "", given: Given::Nothing, found: true },
        Row { case: "its tag without case", by_hero: true, ability: POULTICE, tag: "GEN_IM_CNS_POT_HLT_01", given: Given::Nothing, found: true },
        Row { case: "another tag: the first of the ability", by_hero: true, ability: POULTICE, tag: "other", given: Given::Nothing, found: true },
        Row { case: "another ability: none", by_hero: true, ability: POULTICE + 1, tag: "", given: Given::Nothing, found: false },
        Row { case: "given: that item", by_hero: true, ability: POULTICE, tag: "", given: Given::Poultice, found: true },
        Row { case: "given to another user: that item", by_hero: false, ability: POULTICE, tag: "", given: Given::Poultice, found: true },
        Row { case: "given, not an item: none", by_hero: false, ability: POULTICE, tag: "", given: Given::NotAnItem, found: false },
        Row { case: "another user, nothing given: none in its own items", by_hero: false, ability: POULTICE, tag: "", given: Given::Nothing, found: false },
    ];
    for row in rows {
        let (mut w, hero, item) = poultice_scene(3);
        let area = area_of(&w, hero);
        let other = creature(&mut w, area);
        let user = if row.by_hero { hero } else { other };
        let given = match row.given {
            Given::Nothing => OBJECT_INVALID,
            Given::Poultice => item,
            Given::NotAnItem => hero,
        };
        let expected = row.found.then_some(item);
        assert_eq!(
            item_for_use(&w, user, row.ability, row.tag, given),
            expected,
            "{}",
            row.case
        );
    }
}

/// When an item ability's impact is raised, the use-ability command shall immediately take the caster's reservation off
/// the item, the others' kept; another ability's impact takes none. [RaiseAbilityImpact 0x006AF5D0..0x006AF608]
#[test]
fn an_item_abilitys_impact_releases_the_casters_reservation() {
    for (ability, left_by) in [(POULTICE + 1, 2), (POULTICE, 1)] {
        let (mut w, hero, item) = poultice_scene(1);
        let area = area_of(&w, hero);
        let other = creature(&mut w, area);
        reserved_for(&mut w, item, &[hero, other]);
        with_cast_record(
            &mut w,
            hero,
            CastRecord {
                ability,
                item,
                ..CastRecord::RESET
            },
        );
        let impact = rule_with(&mut w, &item_rows(), |f| {
            animation_impact(f.game.world, f.game.tables, hero, "")
        });
        assert!(impact);
        let expected = if left_by == 2 { vec![hero, other] } else { vec![other] };
        assert_eq!(reservations(&w, item), expected, "ability {ability}");
    }
}

/// When an item ability's command starts, the use-ability command shall immediately refuse it for a cooldown under the
/// found item's tag, and not for one under another tag. [UseAbilityStart 0x00743F50: the item's tag at 0x0074414B;
/// CanUseAbility 0x0071D112]
#[test]
fn an_item_abilitys_cooldown_is_its_items_tag() {
    struct Row {
        case: &'static str,
        cooling: &'static str,
        refused: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "cooling under another tag: free", cooling: "other_potion", refused: false },
        Row { case: "cooling under its own tag: refused", cooling: POULTICE_TAG, refused: true },
    ];
    for row in rows {
        let (mut w, hero, _) = poultice_scene(2);
        running(&mut w, hero, POULTICE, row.cooling, 30.0, 30.0);
        let check = |w: &mut World| {
            rule_with(w, &item_rows(), |f| {
                check_use_why(&mut f.game, hero, POULTICE, "", OBJECT_INVALID)
            })
        };
        match check(&mut w) {
            Err((_, why)) if row.refused => assert!(why.contains("cooldown"), "{}: {why}", row.case),
            other => assert!(other.is_ok(), "{}: {:?}", row.case, other.err()),
        }
        client_update(&mut w, hero, 31.0);
        assert!(check(&mut w).is_ok(), "{}: run out", row.case);
    }
}

/// When a player uses an item, the use-ability command shall immediately queue a use of the item's ability (or the one
/// given) at the user with the item, or refuse with why. [Orders::UseAbility 0x007F6690; UseAbilityStart
/// 0x00743F50]
#[test]
fn using_an_item_queues_its_ability_or_says_why_not() {
    /// What is used.
    #[derive(Clone, Copy)]
    enum Used {
        Poultice,
        NotAnItem,
        NoAbility,
    }
    struct Row {
        case: &'static str,
        by_hero: bool,
        used: Used,
        ability: Option<i32>,
        point: Option<Vec3>,
        outcome: Result<i32, &'static str>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the item's ability at the user", by_hero: true, used: Used::Poultice, ability: None, point: None, outcome: Ok(POULTICE) },
        Row { case: "not an item", by_hero: true, used: Used::NotAnItem, ability: None, point: None, outcome: Err("not an item") },
        Row { case: "a user with no source of it", by_hero: false, used: Used::Poultice, ability: None, point: None, outcome: Err("no source") },
        Row { case: "an item with no ability", by_hero: true, used: Used::NoAbility, ability: None, point: None, outcome: Err("no ability") },
        Row { case: "an ability given, checked as any", by_hero: true, used: Used::NoAbility, ability: Some(POULTICE), point: None, outcome: Ok(POULTICE) },
        Row { case: "at a point with no target: not the ability's target", by_hero: true, used: Used::NoAbility, ability: Some(POULTICE), point: Some(Vec3::new(1.0, 2.0, 0.0)), outcome: Err("not valid") },
    ];
    for row in rows {
        let (mut w, hero, item) = poultice_scene(2);
        let area = area_of(&w, hero);
        let other = creature(&mut w, area);
        let user = if row.by_hero { hero } else { other };
        let used = match row.used {
            Used::Poultice => item,
            Used::NotAnItem => hero,
            Used::NoAbility => {
                w.item_mut(item).unwrap().ability = -1;
                item
            }
        };
        let got = rule_with(&mut w, &item_rows(), |f| {
            use_item(&mut f.game, user, used, None, row.ability, row.point)
        });
        match (got, row.outcome) {
            (Ok(ability), Ok(expected)) => {
                assert_eq!(ability, expected, "{}", row.case);
                let cmd = w.orders(user).unwrap().commands.front().cloned().expect("a command");
                assert_eq!(
                    (cmd.kind, cmd.ints.clone()),
                    (USE_ABILITY, vec![expected]),
                    "{}",
                    row.case
                );
                assert_eq!(cmd.objects, [user, item], "{}", row.case);
                assert!(
                    cmd.player_issued && cmd.strings.is_empty() && cmd.floats.is_empty(),
                    "{}",
                    row.case
                );
            }
            (Err(why), Err(expected)) => assert!(why.contains(expected), "{}: {why}", row.case),
            (got, expected) => panic!("{}: {got:?} against {expected:?}", row.case),
        }
    }
}

/// When an ability's item is asked with party data, the abilities shall immediately answer for type 4 its item instance
/// of the tag (no tag: the first) and for another type held -1, with no tag. [GetAbilityGuiInfo 0x00719A70: 0x00719A78,
/// 0x00719A7F, FindInstance at 0x00719A7A; FindInstance 0x0062AF90: 0x0062AF9C, 0x0062AFA5; GetInstanceList 0x00629F90:
/// 0x00629F9A, 0x00629FA3, 0x00629FA9, 0x00629FAF, 0x00629FB8; FindInList 0x0062A300: 0x0062A365, EqualsNoCase at
/// 0x0062A37B, 0x0062A382]
#[test]
fn an_abilitys_item_is_found_among_the_instances_of_its_type() {
    struct Row {
        case: &'static str,
        kind: i32,
        own: bool,
        instances: &'static [(&'static str, u32)],
        party: bool,
        tag: &'static str,
        found: Option<u32>,
    }
    /// The items two instances hold.
    const A: u32 = 5;
    const B: u32 = 6;
    const ONE: &[(&str, u32)] = &[("a", A)];
    const TWO: &[(&str, u32)] = &[("a", A), ("b", B)];
    #[rustfmt::skip]
    let rows = [
        Row { case: "an item's: its instance, no tag", kind: 4, own: false, instances: ONE, party: true, tag: "", found: Some(A) },
        Row { case: "an item's held as its own only: none", kind: 4, own: true, instances: &[], party: true, tag: "", found: None },
        Row { case: "an item's, two instances, no tag: the first", kind: 4, own: false, instances: TWO, party: true, tag: "", found: Some(A) },
        Row { case: "an item's, tag B without case", kind: 4, own: false, instances: TWO, party: true, tag: "B", found: Some(B) },
        Row { case: "an item's, tag a", kind: 4, own: false, instances: TWO, party: true, tag: "a", found: Some(A) },
        Row { case: "an item's, a tag no instance has", kind: 4, own: false, instances: TWO, party: true, tag: "c", found: None },
        Row { case: "an item's, no party data", kind: 4, own: false, instances: ONE, party: false, tag: "a", found: None },
        Row { case: "a spell, an item instance only: none", kind: 2, own: false, instances: ONE, party: true, tag: "", found: None },
        Row { case: "a spell held: -1", kind: 2, own: true, instances: &[], party: true, tag: "", found: Some(OBJECT_INVALID) },
        Row { case: "a spell held, asked with a tag: none", kind: 2, own: true, instances: &[], party: true, tag: "ring", found: None },
        Row { case: "a skill, an item instance only: none", kind: 3, own: false, instances: ONE, party: true, tag: "", found: None },
        Row { case: "a skill held: -1", kind: 3, own: true, instances: &[], party: true, tag: "", found: Some(OBJECT_INVALID) },
        Row { case: "a talent, an item instance only: none", kind: 1, own: false, instances: ONE, party: true, tag: "", found: None },
        Row { case: "a talent held: -1", kind: 1, own: true, instances: &[], party: true, tag: "", found: Some(OBJECT_INVALID) },
        Row { case: "a type past 4 held: -1", kind: 5, own: true, instances: &[], party: true, tag: "", found: Some(OBJECT_INVALID) },
        Row { case: "no type, held both ways: none", kind: 0, own: true, instances: ONE, party: true, tag: "", found: None },
        Row { case: "no type, its instance's tag: none", kind: 0, own: true, instances: ONE, party: true, tag: "a", found: None },
    ];
    for row in rows {
        let (mut w, c) = scene();
        let ability = of_type(row.kind);
        if row.party {
            party_data(&mut w, c);
        }
        if row.own {
            listed(&mut w, c, AbilityType::Talent, ability);
        }
        for &(tag, item) in row.instances {
            item_instance(&mut w, c, ability, tag, item);
        }
        let found = rule_with(&mut w, &by_type(), |f| {
            get_ability_gui_info(f.game.world, f.game.tables, c, ability, row.tag)
        });
        assert_eq!(found, row.found, "{}", row.case);
    }
}

/// When an item of an item ability new to the party enters its pack, the abilities shall immediately give it to every
/// pool member, each told ABILITY_ACQUIRED with int 0 = 1 once. [OnItemAdded 0x006313A0; AddItemAbilityToMembers
/// 0x0062FA70: 0x0062FACB; AddAbility 0x0071EAC0: 0x0071EB1C, 0x0071EB52, 0x0071EC77, 0x0071EC97;
/// ItemLocation::LoadItemList 0x007626C0: 0x007628F8]
#[test]
fn an_item_ability_entering_the_pack_is_every_members_and_told_once() {
    /// How the items enter: put in the pack one by one, or read from a saved pack.
    #[derive(Clone, Copy, Debug)]
    enum Entry {
        Unequipped,
        SavedPack,
    }
    for entry in [Entry::Unequipped, Entry::SavedPack] {
        let (mut w, hero, active, idle) = item_party();
        let tags = ["potion_a", "potion_a", "potion_b"];
        let items: Vec<u32> = match entry {
            Entry::Unequipped => tags.iter().map(|tag| into_pack(&mut w, tag)).collect(),
            Entry::SavedPack => {
                let party = w.party();
                let saved = |tag: &str| SavedItem {
                    resref: "gen_im_potion".into(),
                    tag: tag.into(),
                    stack: 1,
                    ability: ITEM_ABILITY,
                    ..SavedItem::default()
                };
                rule_with(&mut w, &use_rows(), |f| {
                    tags.iter()
                        .map(|tag| {
                            crate::game::items::saved::restore_item(&mut f.game, party, &saved(tag), Holding::Pack)
                                .unwrap()
                        })
                        .collect()
                })
            }
        };
        for c in [hero, active, idle] {
            assert!(has_item_ability(&mut w, c), "{entry:?}: {c}");
            assert!(
                has_ability_source(&w, c, ITEM_ABILITY, "potion_a", Some(items[0])),
                "{entry:?}: a tag's first item its source"
            );
            assert!(
                !has_ability_source(&w, c, ITEM_ABILITY, "potion_a", Some(items[1])),
                "{entry:?}: not the tag's second"
            );
            assert!(
                has_ability_source(&w, c, ITEM_ABILITY, "potion_b", Some(items[2])),
                "{entry:?}: the second tag a source"
            );
        }
        assert_eq!(acquired(&mut w), each_told(&[hero, active, idle], 1), "{entry:?}");
    }
}

/// Restoring saved backpack consumables into a fresh [`World`] with no installed script host yet (passing live tables
/// only through [`Game`], as save restore does) must still register the party's [`ItemInstance`]s so the items are
/// usable from inventory and the quickbar.
#[test]
fn restoring_saved_pack_consumables_without_installed_script_host_registers_item_abilities() {
    let (mut w, area) = world();
    let hero = w.hero();
    let party = w.party();
    let active = living(&mut w, area);
    rule_with(&mut w, &use_rows(), |f| {
        crate::game::party::membership::script_backend_set_follower_state(&mut f.game, active, 1);
    });
    let saved = SavedItem {
        resref: "gen_im_qck_health_101".into(),
        tag: POULTICE_TAG.into(),
        stack: 3,
        ability: POULTICE,
        ..SavedItem::default()
    };
    let item = rule_with(&mut w, &item_rows(), |f| {
        crate::game::items::saved::restore_item(&mut f.game, party, &saved, Holding::Pack).unwrap()
    });
    for member in [hero, active] {
        assert!(
            has_ability_source(&w, member, POULTICE, POULTICE_TAG, Some(item)),
            "member {member} must receive item ability source during hostless save restore"
        );
    }
    let check = rule_with(&mut w, &item_rows(), |f| {
        check_use_why(&mut f.game, hero, POULTICE, POULTICE_TAG, item)
    });
    assert!(check.is_ok(), "restored poultice must be usable: {:?}", check.err());
}

/// When a creature joins the pool, the abilities shall immediately give it the party's item abilities, each told with
/// ABILITY_ACQUIRED int 0 = 1. [AddToPool 0x0063A020; AddInstancesToStats 0x0062A8A0]
#[test]
fn a_joiner_is_given_the_partys_item_abilities() {
    let (mut w, area) = world();
    crate::test_support::install_item_ability_types(&mut w);
    into_pack(&mut w, "potion_a");
    told(&mut w);
    let late = living(&mut w, area);
    assert!(!has_item_ability(&mut w, late));
    follower(&mut w, late, 2);
    assert!(has_item_ability(&mut w, late));
    assert!(has_ability_source(&w, late, ITEM_ABILITY, "potion_a", None));
    assert_eq!(acquired(&mut w), each_told(&[late], 1));
}

/// When an item ability's last item leaves the pack, the abilities shall immediately take it from each active member,
/// told ABILITY_ACQUIRED with int 0 = -1; an available member keeps it. [RemoveItemAbilityFromMembers 0x0062FB40:
/// 0x0062FC5F, 0x0062FCAC; RemoveAbility 0x0071EF00: mode 2 skipping 0x0071EF66, 0x0071EF73, 0x0071EFD5]
#[test]
fn an_item_abilitys_last_item_leaving_takes_it_from_the_active_party() {
    struct Row {
        case: &'static str,
        second_tag: bool,
        active_keeps: bool,
        told: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "the last item: the active lose it, told", second_tag: false, active_keeps: false, told: true },
        Row { case: "another tag's item held: kept, nothing told", second_tag: true, active_keeps: true, told: false },
    ];
    for row in rows {
        let (mut w, hero, active, idle) = item_party();
        let a = into_pack(&mut w, "potion_a");
        if row.second_tag {
            into_pack(&mut w, "potion_b");
        }
        acquired(&mut w);
        w.destroy(a);
        for c in [hero, active] {
            assert_eq!(has_item_ability(&mut w, c), row.active_keeps, "{}: {c}", row.case);
        }
        assert!(
            has_item_ability(&mut w, idle),
            "{}: an available member keeps it",
            row.case
        );
        assert!(
            !has_ability_source(&w, hero, ITEM_ABILITY, "potion_a", None),
            "{}: the tag gone",
            row.case
        );
        let expected = if row.told {
            each_told(&[hero, active], -1)
        } else {
            vec![]
        };
        assert_eq!(acquired(&mut w), expected, "{}", row.case);
        if !row.second_tag {
            into_pack(&mut w, "potion_a");
            assert_eq!(
                acquired(&mut w),
                each_told(&[hero, active], 1),
                "{}: given again, new to the active alone",
                row.case
            );
        }
    }
}

/// When a creature leaves the active party or the pool, the abilities shall immediately leave every member's item
/// abilities as they were, telling nobody; out of the pool, its party data goes. [CCParty::Remove 0x006377E0:
/// 0x00637828, 0x006378C3, 0x006378EB; GuiAbilitiesRemoveIfOwner 0x00719B50: 0x00719B54; RemoveFromPartyPool
/// 0x0063B8B0: UnregisterAttributes 0x00719B70 at 0x0063B962; HasAbilitySource 0x0071C0B8]
#[test]
fn leaving_the_active_party_or_the_pool_keeps_the_item_abilities() {
    struct Row {
        case: &'static str,
        state: i32,
        party_data_after: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "to available: the party data kept", state: 2, party_data_after: true },
        Row { case: "out of the pool: the party data and instances dropped", state: 0, party_data_after: false },
    ];
    for row in rows {
        let (mut w, hero, active, _) = item_party();
        let potion = into_pack(&mut w, "potion_a");
        party_data(&mut w, active);
        auto_level_up(&mut w, active);
        acquired(&mut w);
        follower(&mut w, active, row.state);
        assert_eq!(
            party_data_held(&w, active),
            (row.party_data_after, row.party_data_after),
            "{}",
            row.case
        );
        assert_eq!(
            w.party_state().item_abilities.contains_key(&active),
            row.party_data_after,
            "{}",
            row.case
        );
        for c in [hero, active] {
            assert!(has_item_ability(&mut w, c), "{}: {c} keeps it", row.case);
            assert!(
                has_ability_source(&w, c, ITEM_ABILITY, "potion_a", None),
                "{}: {c}'s source",
                row.case
            );
        }
        assert!(acquired(&mut w).is_empty(), "{}: nobody told", row.case);
        follower(&mut w, active, 1);
        assert!(
            has_ability_source(&w, active, ITEM_ABILITY, "potion_a", Some(potion)),
            "{}: back in, the item its source",
            row.case
        );
    }
}

/// Survival's first rank.
const SURVIVAL_RANK_ONE: i32 = 100_051;
/// The rank a stale tracking shows.
const STALE: i32 = 3;

/// When AddAbility gives a party member an ability it does not hold, the abilities shall immediately work the party's
/// tracking out again; not for a creature outside the party or an ability held. [AddAbility 0x0071EAC0: the held
/// return at 0x0071EB2E, `CCParty::IsInParty` 0x00631830 at 0x0071EB71..0x0071EB7F]
#[test]
fn a_member_gaining_an_ability_works_the_tracking_out_again() {
    struct Row {
        case: &'static str,
        member: bool,
        ability: i32,
        rank: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "outside the party: not worked out", member: false, ability: TOUGH, rank: STALE },
        Row { case: "held already: not worked out", member: true, ability: PLAIN_TALENT, rank: STALE },
        Row { case: "a new ability of a member: worked out again", member: true, ability: TOUGH, rank: 1 },
    ];
    for row in rows {
        let (mut w, c) = scene();
        if row.member {
            follower(&mut w, c, 1);
        }
        listed(&mut w, c, AbilityType::Skill, SURVIVAL_RANK_ONE);
        listed(&mut w, c, AbilityType::Talent, PLAIN_TALENT);
        stale_survival(&mut w, STALE);
        give(&mut w, c, row.ability);
        assert_eq!(survival_rank(&w), row.rank, "{}", row.case);
    }
}

/// When RemoveAbility takes a held ability from a party member, the abilities shall immediately work the party's
/// tracking out again; not for a creature outside the party or an ability not held. [RemoveAbility 0x0071EF00:
/// IsInParty at 0x0071EFF6; the script command at 0x00669BA2]
#[test]
fn a_member_losing_an_ability_works_the_tracking_out_again() {
    struct Row {
        case: &'static str,
        member: bool,
        ability: i32,
        rank: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "outside the party: not worked out", member: false, ability: SURVIVAL_RANK_ONE, rank: STALE },
        Row { case: "not held: not worked out", member: true, ability: SURVIVAL_RANK_ONE + 1, rank: STALE },
        Row { case: "a held ability of a member: worked out again", member: true, ability: SURVIVAL_RANK_ONE, rank: 0 },
    ];
    for row in rows {
        let (mut w, c) = scene();
        if row.member {
            follower(&mut w, c, 1);
        }
        listed(&mut w, c, AbilityType::Skill, SURVIVAL_RANK_ONE);
        stale_survival(&mut w, STALE);
        let skill = TableRows::default().int(abi_base::ID, "AbilityType", row.ability, AbilityType::Skill.number());
        run_with(&mut w, &skill, c, REMOVE_ABILITY, &[O(c), I(row.ability)]);
        assert_eq!(survival_rank(&w), row.rank, "{}", row.case);
    }
}

// Run the command through the same pending and ability_core scripts for both item sources.
// Keep each event under its type so that an instant impact cannot overwrite the start.
fn run_item_command(allow: bool) -> (World, u32, u32, u32, TableRows) {
    use crate::game::carry_out::{StepCx, step_commands, tests::Bare};
    use crate::game::combat::ability::ABILITY_CORE;
    use crate::gui::explore_actions::{AbilityOrder, use_ability};
    use crate::scripting::commands::names::{
        ADD_COMMAND, COMMAND_USE_ABILITY, GET_EVENT_TYPE, INT_TO_STRING, SET_ABILITY_RESULT,
    };
    let (mut w, hero, other, _) = item_party();
    w.activity_mut(hero).unwrap().active = true;
    health(&mut w, hero, 10.0, 10.0);
    let item = into_pack(&mut w, "potion_a");
    let rows = TableRows::default()
        .int(abi_base::ID, "TargetType", ITEM_ABILITY, TARGET_SELF)
        .int(abi_base::ID, "Speed", ITEM_ABILITY, 0)
        .int(abi_base::ID, "ConjureAnim", ITEM_ABILITY, 0)
        .int(abi_base::ID, "ConjureVFX", ITEM_ABILITY, 0)
        .with(&USE_ROWS);
    assert!(has_ability_source(&w, hero, ITEM_ABILITY, "potion_a", Some(item)));
    if allow {
        let order = run_counted(
            &mut w,
            &rows,
            COMMAND_USE_ABILITY,
            &[
                I(ITEM_ABILITY),
                O(hero),
                F(0.0),
                F(0.0),
                F(0.0),
                F(-1.0),
                Value::String("potion_a".into()),
            ],
            5,
        )
        .remove(0);
        run_with(&mut w, &rows, hero, ADD_COMMAND, &[O(hero), order, I(0), I(0), I(0)]);
    } else {
        assert_eq!(
            rule_with(&mut w, &rows, |f| use_ability(
                &mut f.game,
                ITEM_ABILITY,
                hero,
                item,
                hero,
                None
            )),
            AbilityOrder::Queued
        );
    }
    with_script(&mut w, hero, "pending");
    crate::test_support::declare_events(&mut w, hero, &["32", "31"]);
    let mut scripts = Scripts::default()
        .with(keeper("pending", answer(i32::from(allow))))
        .with(script(
            ABILITY_CORE,
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_EVENT,
                    args: 3,
                },
                Op::Const(I(0)),
                Op::SelfObject,
                Op::Action {
                    command: SET_ABILITY_RESULT,
                    args: 2,
                },
            ],
        ));
    told(&mut w);
    let mut host = Bare::default();
    for i in 0..10 {
        rule_in(&mut w, &rows, Some(&mut scripts), |f| {
            step_commands(
                &mut StepCx {
                    game: &mut f.game,
                    ctx: crate::ai::move_update::PathContext {
                        scene: None,
                        focus: None,
                    },
                    object: hero,
                    now: i as f32 * 0.1,
                    frame_ms: 100.0,
                    update_ms: 100.0,
                },
                &mut host,
            );
        });
        if w.under_way(hero).is_none() || w.finished(hero) {
            break;
        }
    }
    let pending = &w.script_state(hero).unwrap().locals.events["e"];
    assert_eq!(
        pending.kind,
        crate::scripting::event_types::command_pending::KIND,
        "{:?}",
        host.carrier.lines
    );
    assert_eq!(pending.data.objects()[2], item);
    (w, hero, other, item, rows)
}

#[test]
fn refused_item_pending_releases_actual_reserved_item() {
    let (mut w, hero, other, item, rows) = run_item_command(false);
    assert_eq!(
        told_of(&mut w, crate::game::commands::COMMAND_COMPLETE),
        [(hero, vec![USE_ABILITY, FAILED, ITEM_ABILITY])]
    );
    assert!(reservations(&w, item).is_empty());
    assert!(rule_with(&mut w, &rows, |f| crate::game::items::can_use::can_use_item(
        &mut f.game,
        other,
        item
    )));
}

#[test]
fn tagged_item_cast_preserves_item_through_impact() {
    let (w, hero, _, item, _) = run_item_command(true);
    let events = &w.script_state(hero).unwrap().locals.events;
    for kind in [crate::game::combat::ability::ABILITY_CAST_START, ABILITY_CAST_IMPACT] {
        let event = &events[&kind.to_string()];
        assert_eq!(event.kind, kind);
        assert_eq!(event.data.objects()[1], item, "event {kind}");
    }
    assert!(reservations(&w, item).is_empty());
}

/// Orders::UseAbility (0x007F6690) calls QueuePlayerCommand (0x0073D060) for an ordinary item use.
#[test]
fn proof_ability_item_is_player_order() {
    let (mut w, hero, item) = poultice_scene(2);
    let result = rule_with(&mut w, &item_rows(), |f| {
        use_item(&mut f.game, hero, item, None, None, None)
    });
    assert_eq!(result, Ok(POULTICE));
    let cmd = w.orders(hero).unwrap().commands.front().unwrap();
    assert_eq!((cmd.kind, cmd.player_issued), (USE_ABILITY, true));
}

/// Orders::UseAbility (0x007F6690) dispatches ProcessWithEvent immediately, bypassing command 25.
#[test]
fn proof_ability_item_immediate_event_does_not_queue() {
    let (mut w, hero, item) = poultice_scene(2);
    let rows = item_rows().int(abi_base::ID, "ProcessWithEvent", POULTICE, 101);
    let result = rule_with(&mut w, &rows, |f| use_item(&mut f.game, hero, item, None, None, None));
    assert_eq!(result, Ok(POULTICE));
    let queued = w
        .orders(hero)
        .unwrap()
        .commands
        .iter()
        .filter(|cmd| cmd.kind == USE_ABILITY)
        .count();
    assert_eq!(queued, 0);
}
