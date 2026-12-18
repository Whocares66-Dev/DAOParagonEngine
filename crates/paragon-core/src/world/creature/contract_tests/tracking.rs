//! The creature's requirements: the party's tracking, its Survival numbers worked out from the living members
//! (`CCParty::UpdateSurvival` 0x00631F30, party +0x414..0x430, held in game/combat/perception.rs) and the leader's
//! perception update that holds what it tracks in the party's tracked set (+0x418, `FindPerceptionNewcomers`
//! 0x006B8540) without perceiving it.

use super::*;
use crate::scripting::commands::names::SET_FOLLOWER_STATE;

/// Abilities 100051 to 100054, the Survival ranks 1 to 4, and Sense Darkspawn (`ABILITY_SKILL_SENSE_DARKSPAWN`).
const S1: i32 = 100_051;
const S2: i32 = 100_052;
const S3: i32 = 100_053;
const S4: i32 = 100_054;
const SENSE_DARKSPAWN: i32 = 4050;
/// `RACE_DARKSPAWN`.
const DARKSPAWN: i32 = 7;
/// The tolerance a tracking range is compared with, in metres (a product of two table values in a float).
const METRES: f32 = 0.01;

/// The party's tracking as it is stored.
fn survival(w: &World) -> crate::game::combat::perception::Survival {
    w.tracking().survival
}

/// Whether the party's tracked set holds `c`.
fn tracked(w: &World, c: u32) -> bool {
    w.tracking().tracked.contains(&c)
}

/// The party a tracking row works out: the hero's level and abilities, and a member's, killed after it joins or not.
#[derive(Debug)]
struct Party {
    hero: (f32, &'static [i32]),
    member: Option<(f32, &'static [i32])>,
    killed: bool,
}

const HERO_ALONE: Party = Party {
    hero: (10.0, &[]),
    member: None,
    killed: false,
};
const HERO_S1: Party = Party {
    hero: (10.0, &[S1]),
    member: None,
    killed: false,
};
const HERO_S4: Party = Party {
    hero: (10.0, &[S4]),
    member: None,
    killed: false,
};
const MEMBER_S2_S3: Party = Party {
    hero: (10.0, &[S1]),
    member: Some((10.0, &[S2, S3])),
    killed: false,
};
const DEAD_MEMBER: Party = Party {
    hero: (10.0, &[S1]),
    member: Some((20.0, &[S4, SENSE_DARKSPAWN])),
    killed: true,
};
const LEVEL_14_7: Party = Party {
    hero: (10.9, &[S2]),
    member: Some((14.7, &[])),
    killed: false,
};
const SENSE_ALONE: Party = Party {
    hero: (10.0, &[]),
    member: Some((10.0, &[SENSE_DARKSPAWN])),
    killed: false,
};
const SENSE_AND_S2: Party = Party {
    hero: (10.0, &[S2]),
    member: Some((10.0, &[SENSE_DARKSPAWN])),
    killed: false,
};

/// When the party works out its tracking, perception shall immediately store its living members' best Survival rank,
/// the threshold, the range and the flags as the case row says. [UpdateSurvival 0x00631F30: the rank 0x00631FD0, the
/// dead 0x00631FBE, the level 0x00632008-0x0063203E, Sense Darkspawn 0x00632048-0x006320A1, no rank
/// 0x006320A7-0x006320DB, row 1 for Sense Darkspawn 0x0063211B-0x00632141, Stealth 0x006321C8, the threshold
/// 0x006321E2, the range 0x0063222C]
#[test]
fn the_partys_tracking_is_worked_out_from_its_living_members() {
    // survival.gda rows 1–4 against ranges.gda's PrimaryRange of 71 m. Both flags are independent.
    // (party, rank, threshold, range, Sense Darkspawn, APPEAR every update)
    let cases = [
        (HERO_ALONE, 0, -1, 0.0, false, false),
        (HERO_S1, 1, 8, 42.6, false, false),
        (MEMBER_S2_S3, 3, 12, 60.35, false, false),
        (HERO_S4, 4, 10_010, 71.0, false, true),
        (DEAD_MEMBER, 1, 8, 42.6, false, false),
        (LEVEL_14_7, 2, 14, 51.12, false, false),
        (SENSE_ALONE, 0, -1, 42.6, true, false),
        (SENSE_AND_S2, 2, 10, 51.12, true, false),
        (
            Party {
                hero: (10.0, &[S4, SENSE_DARKSPAWN]),
                ..HERO_ALONE
            },
            4,
            10_010,
            71.0,
            true,
            true,
        ),
    ];
    for (party, rank, detect, range, darkspawn, every_update) in cases {
        let (mut w, area) = world();
        let hero = leader(&mut w, Vec3::ZERO);
        learn(&mut w, hero, party.hero.0, party.hero.1);
        if let Some((level, abilities)) = party.member {
            let m = party_member(&mut w, area, level, abilities);
            if party.killed {
                set_with_tables(&mut w, m, HEALTH, CURRENT, 0.0);
            }
        }
        let s = survival(&w);
        assert_eq!((s.rank, s.detect), (rank, detect), "{party:?}");
        assert_eq!(
            (s.darkspawn, s.appear_every_update),
            (darkspawn, every_update),
            "{party:?}"
        );
        assert!((s.range - range).abs() < METRES, "{party:?}: {}", s.range);
    }
}

/// UpdateSurvival (0x00631F30) asks HasAbility (0x0071BEC0) with type 3 for both IDs. That
/// explicit hint selects the skills list alone (0x00719990, 0x007199D0).
#[test]
fn survival_and_sense_darkspawn_only_count_as_skills() {
    let (mut w, _, hero) = tracking_leader(10.0, &[]);
    for id in [S1, SENSE_DARKSPAWN] {
        w.abilities_mut(hero)
            .unwrap()
            .give(crate::game::abilities::held::AbilityType::Talent, id);
    }
    crate::game::combat::perception::refresh_survival(&mut w, &tables(None));
    let s = survival(&w);
    assert_eq!((s.rank, s.detect, s.range, s.darkspawn), (0, -1, 0.0, false));
}

/// UpdateSurvival (0x00631F30, 0x0063222C): the game thread rounds the product and the division
/// to 24 bits (0x00865D67). A single rounding after both gives the next float up for this range.
#[test]
fn the_tracking_range_rounds_the_product_before_dividing() {
    const PRIMARY_UNEVEN: f32 = 71.3;
    const RANGE: i32 = 60;
    const EXPECTED: u32 = 0x422B_1EB8;
    let mut tables = crate::test_support::TableRows::default().float(134, "PrimaryRange", 16, PRIMARY_UNEVEN);
    for row in 1..=4 {
        tables = tables.int(112, "Range", row, RANGE).int(112, "DetectLevel", row, 0);
    }
    let (mut w, _) = world();
    let hero = leader(&mut w, Vec3::ZERO);
    w.abilities_mut(hero)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Skill, S1);
    crate::game::combat::perception::refresh_survival(&mut w, &tables);
    assert_eq!(survival(&w).range.to_bits(), EXPECTED);
}

/// A script command run by `caller` with [`tables`] at hand, as the game always has them: the party's tracking reads
/// them at each working out (`UpdateSurvival` 0x00631F30, 0x006320F2..0x006321B3).
fn call_with_tables(w: &mut World, caller: u32, command: u16, args: &[Value]) {
    let data = tables(None);
    let (ran, _) = crate::test_support::call_with_data(w, Some(&data), caller, command, args, args.len() as u8);
    ran.unwrap();
}

/// AddAbility (253) run by a script with [`tables`].
fn add_ability(w: &mut World, c: u32, ability: i32) {
    call_with_tables(
        w,
        c,
        crate::scripting::commands::names::ADD_ABILITY,
        &[O(c), I(ability), I(0)],
    );
}

/// SetCreatureProperty run by a script with [`tables`].
fn set_with_tables(w: &mut World, c: u32, p: i32, kind: i32, value: f32) {
    call_with_tables(w, c, SET_CREATURE_PROPERTY, &[O(c), I(p), F(value), I(kind)]);
}

/// SetFollowerState run by the hero's script with [`tables`].
fn follower_state_with_tables(w: &mut World, hero: u32, c: u32, state: i32) {
    call_with_tables(w, hero, SET_FOLLOWER_STATE, &[O(c), I(state)]);
}

/// What happens to the hero and the member in a row.
type Act = fn(&mut World, u32, u32);

fn leaves(w: &mut World, hero: u32, m: u32) {
    follower_state_with_tables(w, hero, m, crate::game::party::membership::AVAILABLE);
}
/// No script by any name: the host's machine of [`destroyed`], which runs none.
struct NoScripts;
impl crate::scripting::events::Scripts for NoScripts {
    fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        None
    }
}
/// The member destroyed where the host has installed [`tables`]: the destructor's working out reads them.
fn destroyed(w: &mut World, _: u32, m: u32) {
    let installed: &'static crate::test_support::TableRows = Box::leak(Box::new(tables(None)));
    crate::test_support::install_scripts(w, NoScripts, Some(installed));
    w.destroy(m);
}
fn killed(w: &mut World, _: u32, m: u32) {
    set_with_tables(w, m, HEALTH, CURRENT, 0.0);
}
fn killed_and_revived(w: &mut World, _: u32, m: u32) {
    set_with_tables(w, m, HEALTH, CURRENT, 0.0);
    set_with_tables(w, m, HEALTH, CURRENT, 20.0);
}
fn levelled(w: &mut World, _: u32, m: u32) {
    set_with_tables(w, m, LEVEL, BASE, 20.0);
}
fn level_shown_then_ability(w: &mut World, hero: u32, m: u32) {
    set_with_tables(w, m, LEVEL, BASE, 20.0);
    crate::game::creature_update::refresh_shown_level(w, m);
    add_ability(w, hero, S2);
}

/// When a member leaves, is destroyed, dies or revives, or an ability is added, perception shall immediately work the
/// party's tracking out again; a level raised alone changes nothing. [UpdateSurvival 0x00631F30's callers:
/// CCParty::Remove 0x00637990, ~CCCreature 0x006BAFE0 through Remove (0x006BB120) with the game's tables,
/// OnHealthChanged 0x006BC533 and 0x006BC5C5, AddAbility 0x0071EB7F]
#[test]
fn the_tracking_is_worked_out_again_only_where_the_exe_does() {
    // (case, what happens, the rank and threshold after): the hero with Survival 1, a member with Survival 3.
    const CASES: [(&str, Act, (i32, i32)); 6] = [
        ("the member leaves the active party", leaves, (1, 8)),
        ("the member destroyed", destroyed, (1, 8)),
        ("the member killed", killed, (1, 8)),
        ("the member killed and revived", killed_and_revived, (3, 12)),
        ("the member's level raised to 20", levelled, (3, 12)),
        (
            "new level shown, then an ability added",
            level_shown_then_ability,
            (3, 22),
        ),
    ];
    for (name, act, after) in CASES {
        let (mut w, area) = world();
        let hero = leader(&mut w, Vec3::ZERO);
        learn(&mut w, hero, 10.0, &[S1]);
        let m = party_member(&mut w, area, 10.0, &[S3]);
        assert_eq!((survival(&w).rank, survival(&w).detect), (3, 12), "before {name}");
        act(&mut w, hero, m);
        assert_eq!((survival(&w).rank, survival(&w).detect), after, "{name}");
    }
}

/// AddAbility (0x0071EAC0) calls UpdateSurvival (0x00631F30) before any new RefreshCreatureAttributes
/// (0x0071E300). The member still shows level 10, so Survival 3's +2 gives a threshold of 12.
#[test]
fn survival_uses_the_last_shown_party_level_when_an_ability_is_added() {
    let (mut w, area, hero) = tracking_leader(10.0, &[S1]);
    let m = party_member(&mut w, area, 10.0, &[S3]);
    set_with_tables(&mut w, m, LEVEL, BASE, 20.0);
    add_ability(&mut w, hero, S2);
    assert_eq!((survival(&w).rank, survival(&w).detect), (3, 12));
}

/// Whether the party tracks the quarry.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Tracked,
    Untracked,
}

/// A creature the leader may track 40 m off (50 m where `far`): its level, whether its per-frame update has shown that
/// level to the interface's copy, its side of the party, Trackable, its race.
struct Quarry {
    level: f32,
    shown: bool,
    far: bool,
    side: Side,
    trackable: i32,
    race: i32,
}

const fn shown(level: f32) -> Quarry {
    Quarry {
        level,
        shown: true,
        far: false,
        side: Side::Outsider,
        trackable: 1,
        race: 0,
    }
}
const LEVEL_8: Quarry = shown(8.0);
const LEVEL_8_AT_50: Quarry = Quarry {
    far: true,
    ..shown(8.0)
};
const UNTRACKABLE: Quarry = Quarry {
    trackable: 0,
    ..shown(8.0)
};
const LEVEL_9: Quarry = shown(9.0);
const LEVEL_9_UNSHOWN: Quarry = Quarry {
    shown: false,
    ..shown(9.0)
};
const LEVEL_60_UNSHOWN: Quarry = Quarry {
    shown: false,
    ..shown(60.0)
};
const MEMBER_8_9: Quarry = Quarry {
    side: Side::Member,
    ..shown(8.9)
};
const MEMBER_9: Quarry = Quarry {
    side: Side::Member,
    ..shown(9.0)
};
const DARKSPAWN_30: Quarry = Quarry {
    race: DARKSPAWN,
    ..shown(30.0)
};
const OTHER_RACE_30: Quarry = shown(30.0);
const UNTRACKABLE_DARKSPAWN: Quarry = Quarry {
    trackable: 0,
    ..DARKSPAWN_30
};

/// When the leader's update meets, out of sight and range, a Trackable creature in the Survival range shown at most the
/// threshold, perception shall immediately hold it tracked, unannounced. [FindPerceptionNewcomers 0x006B8540: the query
/// out to the Survival range 0x006B85E1, Trackable 0x006B87A9, the level truncated 0x006B87DD-0x006B87EE, the race
/// 0x006B8805, the flag 0x20 0x006B880F, the tracked set 0x006B8971; the shown level, RefreshCreatureAttributes
/// 0x0071E300 from AIUpdate 0x006BD6D5]
#[test]
fn the_leader_tracks_a_trackable_creature_by_its_shown_level() {
    use Held::*;
    const SD: &[i32] = &[SENSE_DARKSPAWN];
    // (case, the leader's abilities, the quarry, held by the party)
    const CASES: [(&str, &[i32], Quarry, Held); 11] = [
        ("Survival 1, within its 42.6 m", &[S1], LEVEL_8, Tracked),
        ("Survival 1, past its 42.6 m", &[S1], LEVEL_8_AT_50, Untracked),
        ("not Trackable", &[S1], UNTRACKABLE, Untracked),
        ("level 9 shown, past 8", &[S1], LEVEL_9, Untracked),
        ("level 9 never shown: 0", &[S1], LEVEL_9_UNSHOWN, Tracked),
        ("level 60 never shown, Survival 4", &[S4], LEVEL_60_UNSHOWN, Tracked),
        ("a member of 8.9, truncated", &[S1], MEMBER_8_9, Tracked),
        ("a member of 9.0", &[S1], MEMBER_9, Untracked),
        ("Sense Darkspawn: a darkspawn", SD, DARKSPAWN_30, Tracked),
        ("Sense Darkspawn: another race", SD, OTHER_RACE_30, Untracked),
        ("Sense Darkspawn: untrackable", SD, UNTRACKABLE_DARKSPAWN, Untracked),
    ];
    for (name, abilities, q, held) in CASES {
        let (mut w, area, hero) = tracking_leader(10.0, abilities);
        let at = if q.far { 50.0 } else { 40.0 };
        let foe = creature(&mut w, area, 1, Vec3::new(at, 0.0, 0.0));
        set(&mut w, foe, LEVEL, BASE, q.level);
        template_field(&mut w, foe, "creature.concealment.trackable", q.trackable);
        template_field(&mut w, foe, "creature.identity.race", q.race);
        if q.side == Side::Member {
            follower_state_with_tables(&mut w, hero, foe, crate::game::party::membership::ACTIVE);
        }
        if q.shown {
            crate::game::creature_update::refresh_shown_level(&mut w, foe);
        }
        let blind = Sight {
            blind: vec![(hero, foe)],
            ..Sight::default()
        };
        frames(&mut w, &blind, &[16.0]);
        assert_eq!(if tracked(&w, foe) { Tracked } else { Untracked }, held, "{name}");
        assert!(!perceives(&mut w, hero, foe), "{name}");
        assert!(told(&mut w, hero).iter().all(|e| e.1 != foe), "{name}: no event");
    }
}

/// How the host sees the hostile.
#[derive(Clone, Copy, PartialEq)]
enum View {
    InSight,
    OutOfSight,
}

/// Whether the follower perceives the hostile.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Follower {
    Perceives,
    Passes,
}

/// When a creature other than the leader meets a hostile, perception shall never hold it in the party's tracked set: it
/// takes a hostile only in sight and in its own range. [FindPerceptionNewcomers 0x006B8540: the leader's branch, the
/// perceiver the leader and the party's range above 0; 0x006B874B]
#[test]
fn only_the_leader_tracks() {
    use {Follower::*, Held::*, View::*};
    // (case, the hostile's distance, the sight, held by the party, the follower's)
    const CASES: [(&str, f32, View, Held, Follower); 5] = [
        ("20 m off, out of sight", 20.0, OutOfSight, Tracked, Passes),
        ("20 m off, in sight", 20.0, InSight, Untracked, Perceives),
        ("40 m off, past the follower's 30 m", 40.0, InSight, Tracked, Passes),
        ("29 m off, in sight", 29.0, InSight, Untracked, Perceives),
        ("past only the follower's 30 m", 33.0, InSight, Untracked, Passes),
    ];
    for (name, at, view, held, follows) in CASES {
        let (mut w, area, hero) = tracking_leader(10.0, &[S4]);
        let follower = creature(&mut w, area, 0, Vec3::new(0.0, 0.5, 0.0));
        perception_range(&mut w, follower, 30.0);
        let foe = creature(&mut w, area, 1, Vec3::new(at, 0.0, 0.0));
        let sight = Sight {
            blind: if view == OutOfSight {
                vec![(hero, foe), (follower, foe)]
            } else {
                Vec::new()
            },
            ..Sight::default()
        };
        frames(&mut w, &sight, &[16.0]);
        assert_eq!(if tracked(&w, foe) { Tracked } else { Untracked }, held, "{name}");
        assert_eq!(
            if perceives(&mut w, follower, foe) {
                Perceives
            } else {
                Passes
            },
            follows,
            "{name}"
        );
    }
}

/// When the leader's update runs, perception shall immediately make the party's tracked set afresh: one past the
/// Survival range is let go, and one in the leader's own range is perceived with its APPEAR. [FindPerceptionNewcomers
/// 0x006B8540: the set cleared at the leader's pass 0x006B8619]
#[test]
fn the_tracked_set_is_made_afresh_at_each_of_the_leaders_updates() {
    let (mut w, area, hero) = tracking_leader(10.0, &[S4]);
    let foe = creature(&mut w, area, 1, Vec3::new(40.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(tracked(&w, foe) && !perceives(&mut w, hero, foe));
    assert!(told(&mut w, hero).is_empty());
    w.place_mut(foe).unwrap().position = Vec3::new(75.0, 0.0, 0.0);
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(!tracked(&w, foe), "past the 71 m");
    w.place_mut(foe).unwrap().position = Vec3::new(20.0, 0.0, 0.0);
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(perceives(&mut w, hero, foe) && !tracked(&w, foe));
    assert_eq!(
        told(&mut w, hero)
            .iter()
            .filter(|e| e.0 == APPEAR && e.1 == foe)
            .count(),
        1
    );
}

/// What the leader's update does with a friend.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Met {
    Perceived,
    Tracked,
    Passed,
}

/// When the leader's update meets a friend, perception shall take it in within the leader's own range in three
/// dimensions, else hold it tracked where it may be tracked, else pass it by. [FindPerceptionNewcomers 0x006B8540:
/// 0x006B8790-0x006B879D, 0x006B884B-0x006B8857, 0x006B8966, 0x006B8979]
#[test]
fn a_leaders_newcomer_past_its_own_range_is_tracked_not_perceived() {
    // (case, where the friend stands, Trackable, what the leader does)
    const CASES: [(&str, (f32, f32, f32), i32, Met); 3] = [
        ("10 m off in three dimensions", (6.0, 0.0, 8.0), 1, Met::Perceived),
        ("11 m above", (0.0, 0.0, 11.0), 1, Met::Tracked),
        ("20 m off, not Trackable", (20.0, 0.0, 0.0), 0, Met::Passed),
    ];
    for (name, (x, y, z), trackable, met) in CASES {
        let (mut w, area, hero) = tracking_leader(10.0, &[S2]);
        perception_range(&mut w, hero, 10.0);
        let friend = creature(&mut w, area, 0, Vec3::new(x, y, z));
        template_field(&mut w, friend, "creature.concealment.trackable", trackable);
        frames(&mut w, &Sight::default(), &[16.0]);
        let got = match (perceives(&mut w, hero, friend), tracked(&w, friend)) {
            (true, false) => Met::Perceived,
            (true, true) => panic!("{name}: both perceived and tracked"),
            (false, true) => Met::Tracked,
            (false, false) => Met::Passed,
        };
        assert_eq!(got, met, "{name}");
        let appeared = told(&mut w, hero).iter().any(|e| e.0 == APPEAR && e.1 == friend);
        assert_eq!(appeared, met == Met::Perceived, "{name}");
    }
}

/// When the party's tracking has no rank left, perception shall immediately empty the party's tracked set; while a rank
/// remains it shall leave the set as it is. [UpdateSurvival 0x00631F30: the clear of +0x418 at 0x00632097, only in the
/// no-rank branch 0x006320AE]
#[test]
fn the_tracked_set_is_emptied_when_no_rank_remains() {
    use Held::*;
    // (case, the hero's abilities, the hostile still held after the member with Survival 3 leaves)
    const CASES: [(&str, &[i32], Held); 2] = [
        ("no rank remains", &[], Untracked),
        ("the hero's Survival 1 remains", &[S1], Tracked),
    ];
    for (name, abilities, held) in CASES {
        let (mut w, area, hero) = tracking_leader(10.0, abilities);
        let m = party_member(&mut w, area, 10.0, &[S3]);
        let foe = creature(&mut w, area, 1, Vec3::new(40.0, 0.0, 0.0));
        let blind = Sight {
            blind: vec![(hero, foe)],
            ..Sight::default()
        };
        frames(&mut w, &blind, &[16.0]);
        assert!(tracked(&w, foe), "tracked before the member leaves: {name}");
        leaves(&mut w, hero, m);
        assert_eq!(if tracked(&w, foe) { Tracked } else { Untracked }, held, "{name}");
    }
}

/// FindPerceptionNewcomers reads the party's current Survival (0x006B8540).
/// A casualty in an earlier turn can remove the last rank before the leader scans.
#[test]
fn losing_the_last_tracker_before_the_leaders_turn_removes_distant_map_targets() {
    use crate::gui::panels::map::map_creatures;

    let (mut w, area, hero) = tracking_leader(10.0, &[]);
    let scout = party_member(&mut w, area, 10.0, &[S3]);
    let controlled = party_member(&mut w, area, 10.0, &[]);
    let foe = creature(&mut w, area, 1, Vec3::new(40.0, 0.0, 0.0));
    control(&mut w, controlled);
    crate::ai::ai_level::update_ai_level(&mut w, controlled);
    crate::ai::ai_level::update_ai_level(&mut w, hero);
    let on_map = |w: &World| map_creatures(w, &[hero, scout, controlled], controlled).contains(&foe);
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(tracked(&w, foe) && on_map(&w));

    let mut turns = Vec::new();
    let mut f = crate::scripting::delivery::functions(&mut w);
    update_creatures(&mut f.game, 16.0, false, &Sight::default(), &mut |game, id| {
        if id == controlled {
            call_with_tables(
                game.world,
                id,
                SET_CREATURE_PROPERTY,
                &[O(scout), I(HEALTH), F(0.0), I(CURRENT)],
            );
            assert_eq!(survival(game.world).rank, 0);
            assert!(!on_map(game.world));
        }
        if id == controlled || id == hero {
            turns.push(id);
        }
    });
    assert_eq!(turns, [controlled, hero]);
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(
        !on_map(&w),
        "the leader restored a map target with no Survival rank left"
    );
}

/// While the party has Survival 4, perception shall queue the leader APPEAR (int 1 = 1, int 3 = 1) for a stealthed
/// hostile in sight and range at every update, its countdown aside. [FindPerceptionNewcomers 0x006B8540: the flag 0x10
/// at 0x006B891A, SendPerceptionAppear's a4 0x006B8952]
#[test]
fn survival_4_announces_a_stealthed_hostile_at_every_update() {
    // (case, the rank's ability, the APPEARs' ints over two updates)
    const CASES: [(&str, i32, &[[i32; 4]]); 2] = [
        ("Survival 4", S4, &[[1, 1, 0, 1], [1, 1, 0, 1]]),
        ("Survival 3", S3, &[[1, 1, 0, 0]]),
    ];
    for (name, ability, want) in CASES {
        let (mut w, area, hero) = tracking_leader(1.0, &[ability]);
        let foe = creature(&mut w, area, 1, Vec3::new(5.0, 0.0, 0.0));
        template_field(&mut w, foe, "creature.concealment.stealth_mode", 1);
        let data = tables(Some(6000.0));
        frames_with(&mut w, &Sight::default(), Some(&data), &[100.0, 100.0]);
        let told: Vec<Vec<i32>> = told(&mut w, hero)
            .into_iter()
            .filter(|e| e.0 == APPEAR && e.1 == foe)
            .map(|e| e.2)
            .collect();
        let want: Vec<Vec<i32>> = want.iter().map(|a| a.to_vec()).collect();
        assert_eq!(told, want, "{name}");
        assert!(!perceives(&mut w, hero, foe), "{name}");
    }
}
