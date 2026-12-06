//! The combat page's requirements: a deathblow (`Commands::DeathblowStart` 0x00745E10, `DeathblowEnd` 0x00747360): the
//! row and the victim it chooses, the death it gives, the pair it binds, and what the attacker holds until the command
//! ends and gives back at its end; and the row's own rules: table 102 filed and its key matched
//! (`CombatAnimTable::Load` 0x00A3B240, `PickRandomAnimation` 0x00A3A510, `PickRandomRow` 0x00A3A4A0), a large
//! creature's sync place (`FindDeathblowSyncPlacement` 0x006A3780) and IsHumanoid (`ForScript_IsHumanoid` 0x006A25A0).
//! The rule is the commands' (`Commands::DeathblowStart`); it is lodged here, the page's property 12, until the
//! commands' rollout.

use super::*;
use crate::TABLE_APPEARANCE;
use crate::game::combat::attack::combat_anim_table::CombatAnimTable;
use crate::game::combat::attack::deathblow_start::{
    DEATHBLOW_REFUSED, DeathblowChoice, TABLE_SYNC_DEATH, combat_humanoid, deathblow_choice, script_placement,
};
use crate::game::combat::attack::deathblow_sync_position::{SyncRow, deathblow_position};
use crate::game::combat::deathblow::{
    COLUMN_DWARF_OFFSET, DWARF_APPEARANCE, DeathblowHost, DeathblowStarted, END_SAFE_REACH, FLAG_FOLLOWED,
    deathblow_bind, deathblow_start,
};
use crate::game::commands::{ATTACK, CLEARED, CommandData, DEATHBLOW, EXECUTE_EFFECT, SUCCESSFUL};
use crate::math::{Quat, Vec2};
use crate::scripting::value::OBJECT_INVALID;
use crate::test_support::{Tables, creature, world};
use crate::world::game::Data;
use crate::world::properties::TreeOrder;

/// A creature under a deathblow command, in no area.
fn attacker(w: &mut World) -> u32 {
    let a = w.add(ObjectType::Creature, "attacker", "attacker", 0, Vec3::ZERO);
    w.orders_mut(a).unwrap().current = Some(CommandData {
        kind: DEATHBLOW,
        ..CommandData::default()
    });
    a
}

/// `a`'s deathblow command ended with `status`, over no walk grid.
fn end(w: &mut World, a: u32, status: i32) {
    end_over(w, &crate::game::NoTables, a, status);
}

/// `a`'s deathblow command ended with `status`, its end's snap and search over `tables`' walk grid.
fn end_over(w: &mut World, tables: &dyn Data, a: u32, status: i32) {
    let done = w.orders_mut(a).unwrap().current.take().unwrap();
    w.command_ended(tables, a, &done, status, false);
}

/// After a deathblow's cast is added, the deathblow command shall hold the game's time scale until its command ends,
/// however it ends, a game speed event of its cast slowing the world while it holds. [DeathblowStart 0x0074641C,
/// AcquireTimeScale 0x00745DF0; DeathblowEnd 0x007473DE, ReleaseTimeScale 0x005D8240]
#[test]
fn a_deathblow_holds_the_time_scale_until_its_command_ends() {
    for (case, status) in [("a success", SUCCESSFUL), ("a clear", CLEARED)] {
        let mut w = World::default();
        let a = attacker(&mut w);
        w.deathblow_begun(a, 0);
        w.interface_mut().time_scale.animation_event("0.25", a);
        w.interface_mut().time_scale.advance(1.0);
        assert!(w.interface().time_scale.current() < 1.0, "{case}: held");
        end(&mut w, a, status);
        assert_eq!(w.interface().time_scale.current(), 1.0, "{case}: let go");
        w.interface_mut().time_scale.animation_event("0.25", a);
        assert_eq!(
            w.interface().time_scale.current(),
            1.0,
            "{case}: a later event of the attacker's dropped"
        );
    }
}

/// When a deathblow at a large creature's spot begins, the deathblow command shall immediately put the attacker on the
/// camera's follow list, its command's flag 1 set; one with no spot shall never be. [DeathblowStart
/// 0x00746421..0x0074644D: SetObjectFollowed 0x00746440, SetFlag 0x0074644D]
#[test]
fn a_placed_deathblow_has_the_camera_follow_its_attacker() {
    let mut w = World::default();
    let [placed, plain] = [2, 0].map(|placement| {
        let a = attacker(&mut w);
        w.deathblow_begun(a, placement);
        a
    });
    assert_eq!(w.interface().camera_followed, [placed]);
    let flag = |w: &World, c: u32| {
        let flags = &w.orders(c).unwrap().current.as_ref().unwrap().flags;
        flags.get(FLAG_FOLLOWED).copied().unwrap_or(false)
    };
    assert!(flag(&w, placed) && !flag(&w, plain));
}

/// When a creature's deathblow command ends with its flag 1, the deathblow command shall immediately take every entry
/// of the attacker off the camera follow list, another's kept; without the flag it shall be left. [DeathblowEnd
/// 0x007473A8, JZ 0x007473CF, SetObjectFollowed(id, 0) 0x007473CA]
#[test]
fn a_deathblows_end_takes_its_attacker_off_the_follow_list_by_its_flag() {
    // (case, the blow's placement, the list after)
    let cases: [(&str, i32, fn(u32, u32) -> Vec<u32>); 2] = [
        ("with flag 1", 1, |other, _| vec![other]),
        ("without flag 1", 0, |other, a| vec![other, a, a]),
    ];
    for (case, placement, after) in cases {
        let mut w = World::default();
        let a = attacker(&mut w);
        let other = attacker(&mut w);
        w.deathblow_begun(a, placement);
        w.interface_mut().camera_followed.retain(|&c| c != a);
        w.interface_mut().camera_followed.extend([other, a, a]);
        end(&mut w, a, SUCCESSFUL);
        assert_eq!(w.interface().camera_followed, after(other, a), "{case}");
    }
}

/// The end's search: within 5 m of the attacker, as a standing creature's (no direction); inside x < 1 is unsafe.
struct Unsafe;

impl crate::world::game::Data for Unsafe {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn snap_location(
        &self,
        at: Vec3,
        reach: f32,
        toward: Option<Vec2>,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<Option<Vec3>> {
        assert_eq!((reach, toward), (END_SAFE_REACH, None));
        Some(Some(if at.x < 1.0 { Vec3::new(1.0, at.y, 0.0) } else { at }))
    }
}

/// When a deathblow ends, however it ends, the deathblow command shall immediately put the attacker at the nearest safe
/// place within 5 m, and one standing safely shall not be moved. [DeathblowEnd 0x00747403..0x00747459: GetSafeLocation
/// 0x0073E370, SetPosition 0x00695540, 0x0069555E]
#[test]
fn a_deathblow_leaves_its_attacker_on_a_safe_place() {
    let mut w = World::default();
    let unsafe_place = attacker(&mut w);
    let safe = attacker(&mut w);
    w.place_mut(safe).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
    w.take_placed();
    for c in [unsafe_place, safe] {
        w.deathblow_begun(c, 0);
        end_over(&mut w, &Unsafe, c, CLEARED);
    }
    assert_eq!(w.place(unsafe_place).unwrap().position, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(w.place(safe).unwrap().position, Vec3::new(3.0, 0.0, 0.0));
    assert_eq!(w.take_placed(), [unsafe_place], "only the one moved is placed");
}

/// The search's walk grid: the ground at [`crate::test_support::GROUND_UNDER`] everywhere, and each place the safe place is
/// looked for about kept, none found.
struct SearchedFrom(std::cell::RefCell<Vec<Vec3>>);

impl crate::world::game::Data for SearchedFrom {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(crate::test_support::GROUND_UNDER)
    }
    fn snap_location(
        &self,
        at: Vec3,
        _: f32,
        _: Option<Vec2>,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<Option<Vec3>> {
        self.0.borrow_mut().push(at);
        Some(None)
    }
}

/// When a deathblow ends with its attacker's manual placement set, the deathblow command shall snap the attacker to the
/// ground and then look for its safe place about the snapped place, both inside the end. [DeathblowEnd 0x00747360:
/// EndManualPlacement 0x006BA870 (vtable +0x178) before ReverseIfPositive and GetSafeLocation 0x0073E370 at 0x00747447]
#[test]
fn a_deathblows_end_looks_for_the_safe_place_about_the_snapped_place() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
    w.orders_mut(a).unwrap().current = Some(CommandData {
        kind: DEATHBLOW,
        ..CommandData::default()
    });
    w.place_mut(a).unwrap().placement.manual = true;
    let grid = SearchedFrom(std::cell::RefCell::new(Vec::new()));
    end_over(&mut w, &grid, a, CLEARED);
    let snapped = Vec3::new(2.0, 0.0, crate::test_support::GROUND_UNDER);
    assert_eq!(
        w.place(a).unwrap().position,
        snapped,
        "snapped, and no safe place found"
    );
    assert_eq!(*grid.0.borrow(), [snapped], "the one search, about the snapped place");
}

/// When a creature's deathblow ends, the creature shall immediately have its controller interaction count set to 1, not
/// counted up. [DeathblowEnd: SetControllerInteractionCount 0x0069EBB0 at 0x007473E7]
#[test]
fn a_deathblows_end_sets_the_interaction_count_to_one() {
    for (case, before) in [("from 3", Some(3)), ("from 0", Some(0)), ("from none set", None)] {
        let mut w = World::default();
        let a = attacker(&mut w);
        if let Some(count) = before {
            w.creature_data_mut(a).controller.interaction_count = count;
        }
        end(&mut w, a, CLEARED);
        assert_eq!(w.creature_data(a).controller.interaction_count, 1, "{case}");
    }
}

/// When a creature's deathblow ends with its manual placement set, the creature shall immediately clear it and be snapped
/// to the ground inside the end; without it, it shall not be snapped. [DeathblowEnd: CCCreature::EndManualPlacement
/// 0x006BA870, SnapToGround 0x006B1790]
#[test]
fn a_deathblows_end_gives_the_manual_placement_back() {
    for (case, placed) in [("with the manual placement", true), ("without it", false)] {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        w.orders_mut(a).unwrap().current = Some(CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        });
        if placed {
            w.place_mut(a).unwrap().placement.manual = true;
        }
        end_over(&mut w, &crate::test_support::GROUNDED, a, CLEARED);
        assert!(!w.place(a).unwrap().placement.manual, "{case}");
        assert_eq!(crate::test_support::snapped(&w, a), placed, "{case}");
    }
}

/// When a creature's deathblow ends, the deathblow command shall immediately reverse the creature's sync-align rate if
/// it is still running and kept if it already reverses. [DeathblowEnd: SyncAlign::ReverseIfPositive 0x007C1A30 at
/// 0x007473FE]
#[test]
fn a_deathblows_end_reverses_a_running_sync_rate() {
    use crate::animation::sync_align::REVERSE_RATE;
    for (case, before, after) in [("running", 1.0, REVERSE_RATE), ("already reversing", -2.0, -2.0)] {
        let mut w = World::default();
        let a = attacker(&mut w);
        let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(1.0, 0.0, 0.0));
        let r = w.sync_align_mut(a).unwrap().record_mut();
        r.creature = Some(t);
        r.a = Some(1);
        r.b = Some(2);
        r.rate = before;
        end(&mut w, a, CLEARED);
        assert_eq!(w.sync_align(a).unwrap().record().unwrap().rate, after, "{case}");
    }
}

/// When a deathblow command ends, the deathblow command shall immediately run the shared end after it, the command kept
/// as the previous one; for an object that is no creature it shall be all that runs. [DeathblowEnd 0x00747360: JZ
/// 0x0074739E; Commands::EndShared 0x00746900]
#[test]
fn a_deathblows_end_chains_to_the_shared_end() {
    let mut w = World::default();
    let a = attacker(&mut w);
    end(&mut w, a, SUCCESSFUL);
    assert_eq!(
        w.orders(a).unwrap().previous.as_ref().map(|c| c.kind),
        Some(DEATHBLOW),
        "a creature"
    );
    assert!(crate::test_support::look_at_resumes(&w, a) > 0);

    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "chest", "chest", 0, Vec3::ZERO);
    let mut done = CommandData {
        kind: DEATHBLOW,
        ..CommandData::default()
    };
    done.flags.resize(FLAG_FOLLOWED + 1, false);
    done.flags[FLAG_FOLLOWED] = true;
    w.interface_mut().time_scale.acquire(p);
    w.interface_mut().time_scale.animation_event("0.25", p);
    w.interface_mut().time_scale.advance(1.0);
    let slowed = w.interface().time_scale.current();
    w.interface_mut().camera_followed.push(p);
    w.place_mut(p).unwrap().placement.manual = true;
    // A walk grid on which a snap and the search would each move it.
    let grid = crate::test_support::Collision {
        ground: Some(crate::test_support::GROUND_UNDER),
        snap: Some(Some(Vec3::new(1.0, 0.0, 0.0))),
        ..crate::test_support::Collision::default()
    };
    w.command_ended(&grid, p, &done, CLEARED, false);
    assert_eq!(
        (
            w.interface().time_scale.current(),
            w.interface().camera_followed.clone()
        ),
        (slowed, vec![p]),
        "held, followed"
    );
    assert!(w.creature(p).is_none() && w.place(p).unwrap().placement.manual, "kept");
    assert_eq!(w.place(p).unwrap().position, Vec3::ZERO, "no snap, no safe place");
    assert_eq!(w.orders(p).unwrap().previous.as_ref().map(|c| c.kind), Some(DEATHBLOW));
    assert!(crate::test_support::look_at_resumes(&w, p) > 0);
}

/// Table 102 with one humanoid row (a blade, one weapon), apr_base's humanoid row 1, anim_base rows 99 of state 1 and
/// 98 of state 2.
struct Rows;

impl crate::world::game::Data for Rows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (0, "State", 99) => return Some(1),
            (0, "State", 98) => return Some(2),
            _ => {}
        }
        let one = i32::from(matches!(column, "PiercingType" | "WeaponWield"));
        (table == TABLE_SYNC_DEATH && row == 1).then_some(one)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == crate::TABLE_APPEARANCE && column == "CombatModelTree" && row == 1).then(|| "combat_humanoid".into())
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == TABLE_SYNC_DEATH).then_some(2)
    }
}

/// What the target of a choice's case is doing.
#[derive(Clone, Copy, Debug)]
enum Busy {
    Idle,
    /// Under way with this command, static or not.
    Begun(i32, bool),
    /// Under way and its sub-actions done, not yet ended.
    Finished(i32, bool),
    /// Only queued.
    Queued(i32, bool),
}

/// The choice of an automatic or a script's blow (`kind`) at a target of apr_base row 1 busy with `busy`, playing
/// `playing`, the attacker's main hand `main` or none.
fn choose(busy: Busy, kind: i32, playing: Option<i32>, no_target: bool, main_item: bool) -> DeathblowChoice {
    let mut w = World::default();
    let a = attacker(&mut w);
    if main_item {
        let sword = w.add(ObjectType::Item, "sword", "sword", 0, Vec3::ZERO);
        w.insert_part(
            sword,
            crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                base_item: 3,
                ..crate::game::items::ItemTemplate::default()
            }),
        );
        w.holdings_mut(a)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, sword);
    }
    let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(1.0, 0.0, 0.0));
    w.model_state_mut(t).unwrap().appearance = 1;
    let command = |kind, is_static| CommandData {
        id: 7,
        kind,
        is_static,
        ..CommandData::default()
    };
    match busy {
        Busy::Idle => {}
        Busy::Begun(kind, is_static) => {
            w.orders_mut(t).unwrap().current = Some(command(kind, is_static));
            w.orders_mut(t).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(false);
        }
        Busy::Finished(kind, is_static) => w.orders_mut(t).unwrap().current = Some(command(kind, is_static)),
        Busy::Queued(kind, is_static) => w.orders_mut(t).unwrap().commands.push_back(command(kind, is_static)),
    }
    let target = if no_target { OBJECT_INVALID } else { t };
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&Rows);
    deathblow_choice(
        &mut f.game,
        a,
        target,
        kind,
        true,
        Some((1, 1)),
        None,
        playing,
        &mut || 0,
    )
}

/// When an automatic deathblow chooses its row, the deathblow command shall immediately take row 0 for a target busy
/// with a static command but ExecuteEffect or playing a state-1 animation, else the looked-up row. [DeathblowStart
/// 0x00745F00, 0x00745F54..0x00745F92; GetCurrentCommand 0x0073C5F0]
#[test]
fn an_automatic_blow_gives_a_busy_or_fallen_target_the_plain_death() {
    /// Fixture: a script's deathblow type.
    const SCRIPT_ROW: i32 = 5;
    // (case, the target's command, the script's type, the animation playing, the row)
    #[rustfmt::skip]
    let cases = [
        ("idle: the looked-up row", Busy::Idle, 0, None, 1),
        ("a static attack under way: the plain death", Busy::Begun(ATTACK, true), 0, None, 0),
        ("a static attack begun, its sub-actions done: plain", Busy::Finished(ATTACK, true), 0, None, 0),
        ("a static attack only queued is not under way", Busy::Queued(ATTACK, true), 0, None, 1),
        ("ExecuteEffect, static, under way", Busy::Begun(EXECUTE_EFFECT, true), 0, None, 1),
        ("a command that is not static", Busy::Begun(ATTACK, false), 0, None, 1),
        ("an animation of state 1 playing", Busy::Idle, 0, Some(99), 0),
        ("an animation of state 2", Busy::Idle, 0, Some(98), 1),
        ("an animation with no state", Busy::Idle, 0, Some(97), 1),
        ("a script's row skips the busy test", Busy::Begun(ATTACK, true), SCRIPT_ROW, None, SCRIPT_ROW),
        ("a script's row skips the animation test", Busy::Idle, SCRIPT_ROW, Some(99), SCRIPT_ROW),
    ];
    for (case, busy, kind, playing, row) in cases {
        let choice = choose(busy, kind, playing, false, false);
        assert_eq!((choice.row, choice.victim.is_some()), (row, true), "{case}");
    }
}

/// If an automatic deathblow's attacker holds a main-hand item of PiercingType 0, then the deathblow command shall
/// immediately refuse the blow, whatever weapon the host reports for an empty hand. [DeathblowStart
/// 0x00745F11..0x00745F3D, 0x00746456; GetPiercingType 0x007532A0]
#[test]
fn a_main_hand_of_piercing_type_zero_refuses_the_blow() {
    let refused = choose(Busy::Idle, 0, None, false, true);
    assert_eq!((refused.row, refused.victim), (DEATHBLOW_REFUSED, None));
    assert_eq!(
        choose(Busy::Idle, 0, None, false, false).row,
        1,
        "an empty hand takes the host's piercing"
    );
}

/// When a deathblow has no target creature, the deathblow command shall immediately look its row up with the target's
/// columns 0 and played, killing nobody. [DeathblowStart 0x00745EDB, 0x00745F4E]
#[test]
fn a_blow_with_no_target_still_has_its_row_and_kills_nobody() {
    let c = choose(Busy::Idle, 0, None, true, false);
    assert_eq!((c.row, c.placement, c.victim), (1, 0, None));
}

/// Fixture: apr_base rows: a combat humanoid, one that is not, a target whose `OverrideTree` names a sync tree, and one
/// whose is empty.
const HUMAN: i32 = 1;
const BEAST: i32 = 2;
const OGRE: i32 = 5;
const PLAIN: i32 = 6;
/// Fixture: the sync tree `OGRE` names.
const OGRE_TREE: &str = "ogre_sync";
/// Fixture: a script's deathblow type with no spot, one at a large creature's first spot, and at its second.
const SCRIPT_ROW: i32 = 5;
const SPOT_ROW: i32 = 19;
const SECOND_SPOT_ROW: i32 = 20;
/// Fixture: `SPOT_ROW`'s CastAnim in table 102.
const SPOT_CAST: i32 = 400;
/// Fixture: a main hand of a blade, one weapon (PiercingType 1, WeaponWield 1), and one of PiercingType neither 1 nor
/// 2.
const BLADE: (i32, i32) = (1, 1);
const NO_CLASS: (i32, i32) = (3, 1);
/// Fixture: the `DwarfOffset` of `OGRE`'s row in the default table (0x76) and in the second spot's.
const DEFAULT_OFFSET: f32 = 1.5;
const SPOT_OFFSET: f32 = 1.75;
/// The second spot's table (2 + 0x75, 0x00746375).
const SECOND_SPOT_TABLE: i32 = 2 + crate::game::sync::TABLE_LARGE_CREATURES_BASE;
/// Fixture: the dwarf offset a record held before a blow.
const HELD: f32 = 2.0;

/// The tables of the start's cases.
const KIT: Tables = Tables {
    ints: &[(TABLE_SYNC_DEATH, "CastAnim", SPOT_ROW, SPOT_CAST)],
    floats: &[
        (
            crate::game::sync::TABLE_DEATHBLOW_DEFAULT,
            COLUMN_DWARF_OFFSET,
            OGRE,
            DEFAULT_OFFSET,
        ),
        (SECOND_SPOT_TABLE, COLUMN_DWARF_OFFSET, OGRE, SPOT_OFFSET),
    ],
    strings: &[
        (crate::TABLE_APPEARANCE, "CombatModelTree", HUMAN, "combat_humanoid"),
        (
            crate::TABLE_APPEARANCE,
            "CombatModelTree",
            DWARF_APPEARANCE,
            "combat_humanoid",
        ),
        (crate::TABLE_APPEARANCE, "CombatModelTree", BEAST, "combat_beast"),
        (crate::TABLE_APPEARANCE, "OverrideTree", OGRE, OGRE_TREE),
        (crate::TABLE_APPEARANCE, "OverrideTree", PLAIN, ""),
    ],
};

/// An attacker of apr_base row `row` under a deathblow command, and a creature target of row `target_row` 3 m along x.
fn pair(w: &mut World, row: i32, target_row: i32) -> (u32, u32) {
    let a = attacker(w);
    w.model_state_mut(a).unwrap().appearance = row;
    let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(3.0, 0.0, 0.0));
    w.model_state_mut(t).unwrap().appearance = target_row;
    (a, t)
}

/// The start of `a`'s blow of type `kind` at `t` over [`KIT`], a main hand of `hand`.
fn start(w: &mut World, a: u32, t: u32, kind: i32, hand: (i32, i32)) -> DeathblowStarted {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&KIT);
    let mut rand = || 0;
    let host = DeathblowHost {
        gore: true,
        standin: Some(hand),
        attacker_look: None,
        target_look: None,
        target_playing: None,
        rand: &mut rand,
    };
    deathblow_start(&mut f.game, a, t, kind, host)
}

/// The death effects `t` holds.
fn deaths(w: &World, t: u32) -> Vec<crate::game::effects::EffectData> {
    let effects = w.effects(t).unwrap();
    effects
        .iter()
        .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
        .cloned()
        .collect()
}

/// The choice, the cast and the placement of a begun blow.
fn begun(s: DeathblowStarted) -> (DeathblowChoice, i32, Option<crate::game::sync::Placement>) {
    match s {
        DeathblowStarted::Begun { choice, cast, placed } => (choice, cast, placed),
        other => panic!("not begun: {other:?}"),
    }
}

/// Whether `a` is bound to a partner.
fn bound(w: &World, a: u32) -> bool {
    w.sync_align(a).is_some_and(|s| s.bound.is_some())
}

/// If a deathblow's attacker is no creature or no combat humanoid, then the deathblow command shall immediately begin
/// nothing: its temporary trees stay, no tree is asked, nobody dies or is bound. [DeathblowStart: JZ 0x00745EA7,
/// ForScript_IsHumanoid 0x006A25A0 at 0x00745EB6]
#[test]
fn a_deathblow_of_an_attacker_that_is_no_humanoid_begins_nothing() {
    for (case, kind) in [
        ("a beast", ObjectType::Creature),
        ("a placeable of a humanoid's row", ObjectType::Placeable),
    ] {
        let mut w = World::default();
        let (a, t) = pair(&mut w, if kind == ObjectType::Creature { BEAST } else { HUMAN }, OGRE);
        w.get_mut(a).unwrap().kind = kind;
        w.creature_data_mut(a).temporary_trees = vec!["old".into()];
        assert_eq!(
            start(&mut w, a, t, SCRIPT_ROW, BLADE),
            DeathblowStarted::NotHumanoid,
            "{case}"
        );
        assert_eq!(w.creature_data(a).temporary_trees, ["old"], "{case}");
        assert!(w.creature_data(a).tree_orders.is_empty(), "{case}");
        assert!(deaths(&w, t).is_empty() && !bound(&w, a), "{case}");
    }
}

/// When a humanoid's deathblow starts, the deathblow command shall immediately remove the attacker's temporary trees in
/// their order, before the weapon's test, a refused blow's too. [DeathblowStart: RemoveTemporaryAnimationTrees
/// 0x006B5D00 at 0x00745EF9]
#[test]
fn a_deathblows_start_takes_off_the_temporary_trees_first() {
    let mut w = World::default();
    let (a, t) = pair(&mut w, HUMAN, PLAIN);
    w.creature_data_mut(a).temporary_trees = vec!["first".into(), "second".into()];
    assert!(matches!(start(&mut w, a, t, 0, NO_CLASS), DeathblowStarted::Refused(_)));
    let remove = |name: &str| TreeOrder::Apply {
        kind: crate::animation::trees::REMOVE,
        name: name.into(),
    };
    assert_eq!(w.creature_data(a).tree_orders, [remove("first"), remove("second")]);
    assert!(w.creature_data(a).temporary_trees.is_empty());
}

/// When a creature applies an animation tree with its flag, the creature shall keep a kind 0 or 1 name as temporary; a
/// kind 2, no flag, or an empty name shall keep none. [CCCreature::ApplyAnimationTree 0x006B5B30: 0x006B5B3E]
#[test]
fn only_a_flagged_add_is_kept_as_a_temporary_tree() {
    use crate::animation::trees::{APPLY, APPLY_FIRST, REMOVE};
    let mut w = World::default();
    let a = attacker(&mut w);
    for (kind, name, flag) in [
        (APPLY, "zero", true),
        (APPLY_FIRST, "one", true),
        (REMOVE, "two", true),
        (APPLY_FIRST, "plain", false),
        (APPLY_FIRST, "", true),
    ] {
        w.apply_animation_tree(a, kind, name, flag);
    }
    assert_eq!(w.creature_data(a).temporary_trees, ["zero", "one"]);
    assert_eq!(w.creature_data(a).tree_orders.len(), 4, "an empty name asks nothing");
}

/// When a script's deathblow starts, the deathblow command shall immediately take its type as the row with no weapon
/// test, types 19 to 23 giving the placement type - 18 and any other 0. [DeathblowStart: JNZ 0x00745F00,
/// 0x00746180..0x0074618B]
#[test]
fn a_scripts_type_is_the_row_and_19_to_23_its_placement() {
    for (kind, placement) in [(SCRIPT_ROW, 0), (18, 0), (19, 1), (23, 5), (24, 0)] {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        let (choice, ..) = begun(start(&mut w, a, t, kind, NO_CLASS));
        assert_eq!(
            (choice.row, choice.placement, choice.victim),
            (kind, placement, Some(t)),
            "kind {kind}"
        );
        assert_eq!(script_placement(kind), placement, "kind {kind}");
    }
}

/// If a deathblow's target is the attacker itself, or already under a death effect, then the deathblow command shall
/// immediately kill, lend and bind nothing and still play the cast. [DeathblowStart: CMP ESI, EAX at 0x00745EDB]
#[test]
fn a_deathblow_with_no_victim_kills_lends_and_binds_nothing() {
    let mut w = World::default();
    let (a, t) = pair(&mut w, HUMAN, OGRE);
    for (case, target) in [("the attacker itself", a), ("no target", OBJECT_INVALID)] {
        let (choice, cast, placed) = begun(start(&mut w, a, target, SPOT_ROW, BLADE));
        assert_eq!((choice.victim, cast, placed), (None, SPOT_CAST, None), "{case}");
        assert!(deaths(&w, a).is_empty() && !bound(&w, a), "{case}");
        assert!(w.creature_data(a).tree_orders.is_empty(), "{case}");
    }
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&KIT);
    crate::game::effects::death::deathblow_death(&mut f.game, a, t, 0, 0);
    let (choice, ..) = begun(start(&mut w, a, t, 0, BLADE));
    assert_eq!(choice.victim, None, "a target already dying");
    assert_eq!(deaths(&w, t).len(), 1, "killed no more");
    assert!(w.creature_data(a).tree_orders.is_empty());
}

/// If an automatic deathblow's main hand is of a PiercingType neither 1 nor 2, then the deathblow command shall
/// immediately refuse it, with no death, no tree lent and no binding. [DeathblowStart 0x00745F3D, 0x00746456]
#[test]
fn a_deathblow_of_a_main_hand_of_no_class_is_refused() {
    let mut w = World::default();
    let (a, t) = pair(&mut w, HUMAN, OGRE);
    let refused = start(&mut w, a, t, 0, NO_CLASS);
    assert!(matches!(refused, DeathblowStarted::Refused(c) if c.row == DEATHBLOW_REFUSED));
    assert!(deaths(&w, t).is_empty() && !bound(&w, a));
    assert!(w.creature_data(a).tree_orders.is_empty());
}

/// When a deathblow's target is a victim, the deathblow command shall immediately give it one death effect of duration
/// type 6, the attacker its creator, its ints the row and 1, or 1 and 0 with no row. [DeathblowStart 0x00745E10:
/// 0x007461A6..0x00746234]
#[test]
fn a_deathblow_kills_its_victim_with_the_row_or_the_plain_death() {
    for (case, kind, ints) in [
        ("a script's row", SCRIPT_ROW, vec![SCRIPT_ROW, 1]),
        ("the plain death", 0, vec![1, 0]),
    ] {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        let (choice, ..) = begun(start(&mut w, a, t, kind, BLADE));
        assert_eq!(choice.victim, Some(t), "{case}");
        let d = deaths(&w, t);
        assert_eq!(d.len(), 1, "{case}");
        assert_eq!((d[0].creator, d[0].script.ints().to_vec()), (a, ints), "{case}");
    }
    // Through the whole command: a script's CommandDeathBlow given and the attacker's first frame stepped.
    use crate::game::commands::contract_tests::{FRAME_MS, Stage, open_body};
    /// Every appearance a combat humanoid's, and every animation row named: the cast the start adds is a play of a row
    /// the animation table knows (`CSSubActionHandler::PlayAnimation` 0x007A4390 fails a row without a name).
    const HUMANOIDS: Tables = Tables {
        strings: &[
            (
                crate::TABLE_APPEARANCE,
                "CombatModelTree",
                crate::test_support::ANY,
                "combat_humanoid",
            ),
            (
                crate::tables::anim_base::ID,
                "AnimName",
                crate::test_support::ANY,
                "clip",
            ),
        ],
        ..Tables::NONE
    };
    /// Where the attacker stands, and how far along +x its target is: within a human's reach.
    const HERE: Vec3 = Vec3::new(10.0, 10.0, 0.0);
    const CLOSE: f32 = 1.8;
    let mut s = Stage::new();
    s.data = Some(&HUMANOIDS);
    let a = s.creature(HERE);
    let t = s.creature(HERE + Vec3::X * CLOSE);
    s.fighters.insert(a, open_body(HERE));
    s.show(a);
    s.give_open_ground();
    for c in [a, t] {
        s.w.model_state_mut(c).unwrap().appearance = 1;
    }
    let blow = s
        .cmd(
            a,
            crate::scripting::commands::names::COMMAND_DEATH_BLOW,
            &[O(t), I(SCRIPT_ROW)],
        )
        .remove(0);
    s.give(a, &blow);
    s.frame(FRAME_MS);
    assert_eq!(s.current(a), DEATHBLOW, "the command under way");
    let d = deaths(&s.w, t);
    assert_eq!(
        d.iter().map(|e| e.creator).collect::<Vec<_>>(),
        [a],
        "the death effect is the start's"
    );
}

/// When a deathblow at a large creature's spot kills, the deathblow command shall immediately give the death effect
/// engine int 3 = 1 and its death show no sync; a blow with no spot leaves it unset. [DeathblowStart 0x0074621D,
/// 0x0074622B]
#[test]
fn a_placed_kill_is_marked_unsync() {
    for (case, kind, placed) in [("at a spot", SPOT_ROW, true), ("with no spot", SCRIPT_ROW, false)] {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        let (choice, ..) = begun(start(&mut w, a, t, kind, BLADE));
        assert_eq!(choice.placement != 0, placed, "{case}");
        assert_eq!(deaths(&w, t)[0].engine.ints().get(3) == Some(&1), placed, "{case}");
        assert_eq!(
            crate::game::effects::death::death_shown(&w, t).map(|s| s.1),
            Some(!placed),
            "{case}"
        );
    }
}

/// When a deathblow's victim's apr_base row names a sync tree, the deathblow command shall immediately lend it to the
/// attacker, applied first and temporary, its name the command's string 0, until the next blow's start.
/// [DeathblowStart: GetSyncTreeName 0x006A51C0 at 0x0074625D, sub-action 5 at 0x007462C7, 0x007462DA]
#[test]
fn a_deathblow_lends_the_victims_sync_tree_until_the_next_blow() {
    let tree = |kind, name: &str| TreeOrder::Apply {
        kind,
        name: name.into(),
    };
    let mut w = World::default();
    let (a, t) = pair(&mut w, HUMAN, OGRE);
    begun(start(&mut w, a, t, SCRIPT_ROW, BLADE));
    assert_eq!(
        w.creature_data(a).tree_orders,
        [tree(crate::animation::trees::APPLY_FIRST, OGRE_TREE)]
    );
    assert_eq!(w.creature_data(a).temporary_trees, [OGRE_TREE]);
    assert_eq!(w.orders(a).unwrap().current.as_ref().unwrap().strings, [OGRE_TREE]);
    w.creature_data_mut(a).tree_orders.clear();
    let other = w.add(ObjectType::Creature, "other", "other", 0, Vec3::new(0.0, 3.0, 0.0));
    w.model_state_mut(other).unwrap().appearance = PLAIN;
    begun(start(&mut w, a, other, SCRIPT_ROW, BLADE));
    assert_eq!(
        w.creature_data(a).tree_orders,
        [tree(crate::animation::trees::REMOVE, OGRE_TREE)],
        "taken off, none lent"
    );
    assert!(w.creature_data(a).temporary_trees.is_empty());
}

/// When a deathblow starts, the deathblow command shall immediately play as its cast animation 107 for row 0 and the
/// row's CastAnim otherwise. [DeathblowStart 0x00746300, GetDeathAnimation 0x005CA740 at 0x0074630F]
#[test]
fn a_deathblows_cast_is_107_or_its_rows_cast_anim() {
    for (case, kind, want) in [
        ("row 0", 0, crate::game::performing::DEATHBLOW_DEFAULT_CAST),
        ("a spot's row", SPOT_ROW, SPOT_CAST),
    ] {
        let mut w = World::default();
        let (a, t) = pair(&mut w, HUMAN, PLAIN);
        let (_, cast, _) = begun(start(&mut w, a, t, kind, BLADE));
        assert_eq!(cast, want, "{case}");
    }
}

/// When a deathblow has a victim, the deathblow command shall immediately bind the attacker to it with its manual
/// placement set. [DeathblowStart 0x0074635F, 0x007463D9]
#[test]
fn a_deathblow_binds_its_attacker_to_its_victim() {
    let mut w = World::default();
    let (a, t) = pair(&mut w, HUMAN, PLAIN);
    begun(start(&mut w, a, t, SCRIPT_ROW, BLADE));
    assert_eq!(w.sync_align(a).unwrap().bound, Some(t));
    assert_eq!(i32::from(w.place(a).unwrap().placement.manual), 1);
}

/// When a deathblow is not refused, the deathblow command shall immediately set the attacker's dwarf offset to 1.0,
/// then for a dwarf with a victim to the victim's row's DwarfOffset (rows: the tables).
/// [DeathblowStart 0x0074618F, 0x007463AB; SetDwarfOffsetFromTable 0x007C1600 at 0x007463D4]
#[test]
fn a_dwarfs_offset_is_the_victims_rows() {
    // (case, the attacker's row, the target's row or none for no target, the type, the main hand, the offset after)
    #[rustfmt::skip]
    let cases = [
        ("a dwarf at a row of the default table", DWARF_APPEARANCE, Some(OGRE), SCRIPT_ROW, BLADE, DEFAULT_OFFSET),
        ("a dwarf at the second spot: its table", DWARF_APPEARANCE, Some(OGRE), SECOND_SPOT_ROW, BLADE, SPOT_OFFSET),
        ("a dwarf at a row with no offset: 1.0", DWARF_APPEARANCE, Some(PLAIN), SCRIPT_ROW, BLADE, 1.0),
        ("no dwarf: 1.0", HUMAN, Some(OGRE), SCRIPT_ROW, BLADE, 1.0),
        ("no victim: 1.0 all the same", HUMAN, None, SCRIPT_ROW, BLADE, 1.0),
        ("a refused blow leaves the offset", HUMAN, Some(PLAIN), 0, NO_CLASS, HELD),
    ];
    for (case, row, target_row, kind, hand, offset) in cases {
        let mut w = World::default();
        let (a, t) = pair(&mut w, row, target_row.unwrap_or(PLAIN));
        w.sync_align_mut(a).unwrap().set_dwarf_offset(HELD);
        start(
            &mut w,
            a,
            if target_row.is_some() { t } else { OBJECT_INVALID },
            kind,
            hand,
        );
        assert_eq!(
            w.sync_align(a).unwrap().record().unwrap().dwarf_offset,
            offset,
            "{case}"
        );
    }
    // The binding alone: a dwarf takes the offset, another attacker keeps what it held.
    const DWARF: Tables = Tables {
        floats: &[(
            crate::game::sync::TABLE_DEATHBLOW_DEFAULT,
            COLUMN_DWARF_OFFSET,
            DWARF_APPEARANCE + 1,
            DEFAULT_OFFSET,
        )],
        ..Tables::NONE
    };
    for (attacker_row, offset) in [(DWARF_APPEARANCE, DEFAULT_OFFSET), (DWARF_APPEARANCE + 1, HELD)] {
        let mut w = World::default();
        let a = attacker(&mut w);
        let t = w.add(ObjectType::Creature, "target", "target", 0, Vec3::new(3.0, 0.0, 0.0));
        w.sync_align_mut(a).unwrap().set_dwarf_offset(HELD);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&DWARF);
        deathblow_bind(
            f.game.world,
            f.game.tables(),
            a,
            t,
            0,
            Some(attacker_row),
            Some(DWARF_APPEARANCE + 1),
        );
        assert_eq!(w.sync_align(a).unwrap().bound, Some(t));
        assert_eq!(
            w.sync_align(a).unwrap().record().unwrap().dwarf_offset,
            offset,
            "attacker row {attacker_row}"
        );
    }
}

/// When a deathblow fills its request, the deathblow command shall immediately have its request stand off by both
/// spaces and 1.2 at share 0.15 with no spot, and name the spot's table at the target's row with one. [DeathblowStart
/// 0x00746325..0x0074639D, DeathblowParams]
#[test]
fn a_deathblows_request_stands_off_or_names_the_spots_table() {
    use crate::game::sync::{
        DEATHBLOW_SLIDE_SHARE, DEATHBLOW_STAND_OFF, TABLE_LARGE_CREATURES_BASE, deathblow_request,
    };
    let off = deathblow_request(7, 0, Some(PLAIN), 0.8);
    assert_eq!((off.partner, off.initiator, off.table), (7, true, 0));
    assert_eq!(
        (off.float2, off.percentage),
        (-(0.8 + DEATHBLOW_STAND_OFF), DEATHBLOW_SLIDE_SHARE)
    );
    let spot = deathblow_request(7, 2, Some(PLAIN), 0.8);
    assert_eq!(
        (spot.table, spot.row, spot.float2),
        (2 + TABLE_LARGE_CREATURES_BASE, PLAIN, 0.0)
    );
    let none = deathblow_request(7, 2, None, 0.8);
    assert_eq!((none.table, none.float2), (0, 0.0));
}

/// When a deathblow with a victim and no spot places its cast, the deathblow command shall immediately turn the
/// attacker to its bound victim and stand it off on the line between by the request's slide share.
/// [AddPlayAnimationSubAction 0x007A5FC0, ComputeClipPlacement 0x007A5A30 at 0x007A6061; SetObject(0) 0x007A60BD]
#[test]
fn a_deathblows_cast_is_placed_against_its_bound_victim() {
    // (case, where the victim stands)
    let cases = [
        ("a victim along x", Vec3::new(10.0, 0.0, 0.0)),
        ("a victim along y, another along x", Vec3::new(0.0, 10.0, 0.0)),
    ];
    for (case, at) in cases {
        let mut w = World::default();
        let a = attacker(&mut w);
        let near = w.add(ObjectType::Creature, "near", "near", 0, Vec3::new(10.0, 0.0, 0.0));
        let t = w.add(ObjectType::Creature, "target", "target", 0, at);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&Unsafe);
        let placed = deathblow_bind(f.game.world, f.game.tables(), a, t, 0, None, None).expect("a placement");
        assert_eq!(w.sync_align(a).unwrap().bound, Some(t), "{case}");
        assert_ne!(
            w.sync_align(a).unwrap().bound,
            Some(near),
            "{case}: not the nearer creature"
        );
        assert_eq!(placed.percentage, crate::game::sync::DEATHBLOW_SLIDE_SHARE, "{case}");
        assert_eq!(placed.facing, Some(at.to_angle()), "{case}");
        let stood = placed.position.expect("moved");
        let along = at.normalized();
        assert!(
            stood.distance(along * stood.dot(along)) < 1e-6,
            "{case}: on the line, {stood:?}"
        );
        assert!(stood.dot(along) < at.length(), "{case}: short of the victim");
    }
}

// The row of table 102 and a large creature's sync place.

/// The first of the five sync tables, 118 to 122 (`GetSyncPlacement(i + 0x75)` at 0x006A37D3).
const FIRST_SYNC_TABLE: i32 = 118;
/// How near the attacker a sync spot must be (`s_deathblowSyncMaxDistance`, 0x00C02208).
const SYNC_REACH: f32 = 1.5;

/// When a script asks whether a creature is a humanoid, the creature shall immediately answer true only where its
/// appearance's CombatModelTree, as it stands now, contains "combat_humanoid", case matched. [ForScript_IsHumanoid
/// 0x006A25A0, 0x006A25AC; IsCombatHumanoid 0x0069F030: 0x0069F07D, 0x0069F097, 0x0069F0B7]
#[test]
fn a_humanoid_is_a_creature_whose_combat_tree_names_combat_humanoid() {
    /// apr_base's CombatModelTree by row: 1 a humanoid, 2 the same name with capitals, 3 a dragon, 4 an empty cell; 5
    /// has no cell.
    const COMBAT_TREES: Tables = Tables {
        strings: &[
            (TABLE_APPEARANCE, "CombatModelTree", 1, "combat_humanoid.anb"),
            (TABLE_APPEARANCE, "CombatModelTree", 2, "Combat_Humanoid.anb"),
            (TABLE_APPEARANCE, "CombatModelTree", 3, "c_dragona_cbt.anb"),
            (TABLE_APPEARANCE, "CombatModelTree", 4, ""),
        ],
        ..Tables::NONE
    };
    // (case, tables, appearance, a humanoid)
    let cases: [(&str, Option<&dyn Data>, i32, bool); 6] = [
        ("combat_humanoid", Some(&COMBAT_TREES), 1, true),
        ("Combat_Humanoid", Some(&COMBAT_TREES), 2, false),
        ("a dragon's tree", Some(&COMBAT_TREES), 3, false),
        ("an empty cell", Some(&COMBAT_TREES), 4, false),
        ("no cell", Some(&COMBAT_TREES), 5, false),
        ("no tables", None, 1, false),
    ];
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for (case, data, appearance, humanoid) in cases {
        w.model_state_mut(c).unwrap().appearance = appearance;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = data;
        assert_eq!(combat_humanoid(f.game.world, f.game.tables(), c), humanoid, "{case}");
    }
}

/// Table 102 as plain cells: its row count, and each row's ID with its PiercingType, Position, Appearance, WeaponWield
/// and Partsbased, `None` a cell the getter does not answer.
struct Table102 {
    count: i32,
    rows: Vec<(i32, [Option<i32>; 5])>,
}

impl Data for Table102 {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == TABLE_SYNC_DEATH).then_some(())?;
        let column = ["PiercingType", "Position", "Appearance", "WeaponWield", "Partsbased"]
            .iter()
            .position(|c| *c == column)?;
        self.rows.iter().find(|(id, _)| *id == row)?.1[column]
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == TABLE_SYNC_DEATH).then_some(self.count)
    }
}

/// A row of table 102 of a blade (PiercingType 1) in one weapon (WeaponWield 1), every other column 0.
fn blade_row(id: i32) -> (i32, [Option<i32>; 5]) {
    (id, [Some(1), Some(0), Some(0), Some(1), Some(0)])
}

/// A row of table 102 of `piercing` and `wield`, every other column 0.
fn weapon_row(id: i32, piercing: i32, wield: i32) -> (i32, [Option<i32>; 5]) {
    (id, [Some(piercing), Some(0), Some(0), Some(wield), Some(0)])
}

/// The row a deathblow with no target, of the attacker's (PiercingType, WeaponWield) `weapon`, picks from `table` with
/// each rand() answering `roll`, and how many were drawn.
fn picked_from(table: &dyn Data, weapon: (i32, i32), roll: u32) -> (i32, u32) {
    let mut w = World::default();
    let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(table);
    let mut drawn = 0;
    let choice = deathblow_choice(
        &mut f.game,
        a,
        OBJECT_INVALID,
        0,
        false,
        Some(weapon),
        None,
        None,
        &mut || {
            drawn += 1;
            roll
        },
    );
    (choice.row, drawn)
}

/// When a deathblow's row is looked up the first time, the deathblow command shall immediately file table 102's rows
/// from ID 1 to below its count by their IDs, a row missing any of the five cells left out. [Load 0x00A3B240:
/// 0x00A3B321, 0x00A3B3A6, 0x00A3B3B5, 0x00A3B3B7, 0x00A3B493, 0x00A3B4D4]
#[test]
fn table_102_is_filed_from_row_1_below_its_count_by_id() {
    const BLADE: (i32, i32) = (1, 1);
    let first_four = vec![blade_row(0), blade_row(1), blade_row(2), blade_row(3)];
    let mut gappy = vec![blade_row(1)];
    for missing in 0..5 {
        let (id, mut cells) = blade_row(2 + missing as i32);
        cells[missing] = None;
        gappy.push((id, cells));
    }
    gappy.push(blade_row(7));
    // (case, the table, the roll, (the row, the draws))
    #[rustfmt::skip]
    let cases = [
        ("rows 1 and 2 of a count of 3: the first", Table102 { count: 3, rows: first_four.clone() }, 0, (1, 1)),
        ("rows 1 and 2 of a count of 3: the second", Table102 { count: 3, rows: first_four.clone() }, 1, (2, 1)),
        ("two rows filed: rand() % 2", Table102 { count: 3, rows: first_four.clone() }, 2, (1, 1)),
        ("a count of 1 files nothing", Table102 { count: 1, rows: first_four.clone() }, 0, (0, 0)),
        ("a count of 0 files nothing", Table102 { count: 0, rows: first_four }, 0, (0, 0)),
        ("a missing cell: rows 1 and 7 alone", Table102 { count: 8, rows: gappy.clone() }, 1, (7, 1)),
        ("a missing cell, rolled 3", Table102 { count: 8, rows: gappy }, 3, (7, 1)),
        ("the IDs, not their places: 4", Table102 { count: 10, rows: vec![blade_row(4), blade_row(9)] }, 0, (4, 1)),
        ("the IDs, not their places: 9", Table102 { count: 10, rows: vec![blade_row(4), blade_row(9)] }, 1, (9, 1)),
    ];
    for (case, table, roll, expected) in cases {
        assert_eq!(picked_from(&table, BLADE, roll), expected, "{case}");
    }
}

/// When a deathblow's row is picked from its key's rows, the deathblow command shall immediately answer 0 for none and
/// one alone without a draw, else the row at rand() % n, drawing once. [PickRandomRow 0x00A3A4A0:
/// 0x00A3A4B0..0x00A3A4C4, 0x00A3A4CC, 0x00A3A4CE, 0x00A3A4D5, 0x00A3A505]
#[test]
fn a_deathblows_row_is_rand_mod_n_of_its_keys_rows() {
    const BLADE: (i32, i32) = (1, 1);
    let table = |ids: &[i32]| Table102 {
        count: 24,
        rows: ids.iter().map(|&id| blade_row(id)).collect(),
    };
    // (case, the key's rows, the roll, (the row, the draws))
    let cases: [(&str, Vec<i32>, u32, (i32, u32)); 5] = [
        ("no rows: 0, no draw", vec![], 5, (0, 0)),
        ("one row: no draw", vec![7], 5, (7, 0)),
        ("three rows, rolled 4", vec![3, 9, 15], 4, (9, 1)),
        ("three rows, rolled 5", vec![3, 9, 15], 5, (15, 1)),
        ("three rows, rolled 6", vec![3, 9, 15], 6, (3, 1)),
    ];
    for (case, ids, roll, expected) in cases {
        assert_eq!(picked_from(&table(&ids), BLADE, roll), expected, "{case}");
    }
}

/// When a deathblow's key is matched, the deathblow command shall immediately take the rows whose PiercingType is
/// within the key's bits, Position, Appearance and WeaponWield equal, Partsbased sharing a bit or 0. [Load 0x00A3B5F4,
/// 0x00A3B5FB, 0x00A3B6AA..0x00A3B726; PickRandomAnimation 0x00A3A510, 0x00A3A52C]
#[test]
fn a_deathblows_key_matches_its_rows_column_by_column() {
    // The five columns in `DEATHBLOW_COLUMNS`' fields: PiercingType; Position, Appearance, WeaponWield; Partsbased.
    let key = |piercing: u32, position: u32, look: u32, wield: u32, partsbased: u32| {
        [piercing, position, look, wield, partsbased]
    };
    let fields = |k: [u32; 5]| [vec![k[0]], vec![k[1], k[2], k[3]], vec![k[4]]];
    let pick = |rows: &[(i32, [u32; 5])], k: [u32; 5], roll: u32| {
        let filed: Vec<(i32, [Vec<u32>; 3])> = rows.iter().map(|&(id, row)| (id, fields(row))).collect();
        let table = CombatAnimTable::of_rows(&filed);
        let [first, second, third] = fields(k);
        let packed = table.pack_key_from_lists([&first, &second, &third]) as i32;
        let mut drawn = 0;
        let row = table.pick_random_row(packed, &mut || {
            drawn += 1;
            roll
        });
        (row, table.rows(packed).len(), drawn)
    };
    let blade = key(1, 0, 0, 1, 0);
    let mixed = [(5, blade), (6, blade), (7, blade), (8, key(1, 1, 1, 0, 0))];
    let piercing = [(1, key(0, 0, 0, 1, 0)), (2, key(1, 0, 0, 1, 0))];
    let second = [
        (1, key(1, 0, 0, 1, 0)),
        (2, key(1, 0, 0, 2, 0)),
        (3, key(1, 1, 1, 0, 0)),
    ];
    let gore = [
        (1, key(1, 0, 0, 1, 0)),
        (2, key(1, 0, 0, 1, 1)),
        (3, key(1, 0, 0, 1, 2)),
    ];
    let spill = [(5, key(0, 0, 1, 0, 0)), (6, key(1, 0, 0, 1, 1))];
    // (case, the rows, the key, the roll, (the row, the key's row count, the draws))
    #[rustfmt::skip]
    let cases: [(&str, &[(i32, [u32; 5])], [u32; 5], u32, (i32, usize, u32)); 15] = [
        ("one row of its key", &mixed, key(1, 1, 1, 0, 0), 4, (8, 1, 0)),
        ("three rows of its key", &mixed, blade, 4, (6, 3, 1)),
        ("no row of its key", &mixed, key(1, 1, 0, 0, 0), 4, (0, 0, 0)),
        ("a blade finds the blunt rows too", &piercing, key(1, 0, 0, 1, 0), 0, (1, 2, 1)),
        ("a blade finds its own", &piercing, key(1, 0, 0, 1, 0), 1, (2, 2, 1)),
        ("a blunt key only its own", &piercing, key(0, 0, 0, 1, 0), 1, (1, 1, 0)),
        ("a wield of 1", &second, key(1, 0, 0, 1, 0), 1, (1, 1, 0)),
        ("a wield of 3 finds neither 1 nor 2", &second, key(1, 0, 0, 3, 0), 1, (0, 0, 0)),
        ("another Position finds nothing", &second, key(1, 1, 0, 0, 0), 1, (0, 0, 0)),
        ("Position and Appearance equal", &second, key(1, 1, 1, 0, 0), 1, (3, 1, 0)),
        ("gore finds the rows of 0 and 1", &gore, key(1, 0, 0, 1, 1), 1, (2, 2, 1)),
        ("no gore finds the rows of 0", &gore, key(1, 0, 0, 1, 0), 1, (1, 1, 0)),
        ("a key of 2 finds 0 and 2, not 1", &gore, key(1, 0, 0, 1, 2), 1, (3, 2, 1)),
        ("a wield too wide spills into Appearance", &spill, key(0, 0, 0, 2, 0), 1, (5, 1, 0)),
        ("a PiercingType past the key's width finds nothing", &spill, key(2, 0, 0, 1, 1), 1, (0, 0, 0)),
    ];
    for (case, rows, k, roll, expected) in cases {
        assert_eq!(pick(rows, k, roll), expected, "{case}");
    }
    // A key's rows in the order of their own packed keys, the table's order within one.
    let ordered = [
        (1, key(1, 0, 0, 1, 1)),
        (2, key(0, 0, 0, 1, 0)),
        (3, key(1, 0, 0, 1, 0)),
        (4, key(0, 0, 0, 1, 0)),
    ];
    let picks: Vec<i32> = (0..4).map(|roll| pick(&ordered, key(1, 0, 0, 1, 1), roll).0).collect();
    assert_eq!(picks, [2, 4, 3, 1]);
}

/// When a deathblow has no target, the deathblow command shall immediately look its row up by the attacker's
/// PiercingType and weapon style alone, a blade finding the blunt rows before its own. [DeathblowStart
/// 0x007460DB..0x0074613F]
#[test]
fn a_deathblow_with_no_target_is_looked_up_by_its_weapon() {
    // Rows 2 blunt (PiercingType 0) in one weapon, 4 a blade in one weapon, 6 a blade in WeaponWield 2.
    let table = Table102 {
        count: 8,
        rows: vec![weapon_row(2, 0, 1), weapon_row(4, 1, 1), weapon_row(6, 1, 2)],
    };
    // (case, the item's piercing and wield, the roll, (the row, the draws))
    const CASES: [(&str, (i32, i32), u32, (i32, u32)); 4] = [
        ("a blade in one weapon, rolled 0: the blunt row", (1, 1), 0, (2, 1)),
        ("a blade in one weapon, rolled 1: its own", (1, 1), 1, (4, 1)),
        ("a blunt weapon (the item's 2): the blunt row alone", (2, 1), 1, (2, 0)),
        ("a blade in WeaponWield 2: that row alone", (1, 2), 1, (6, 0)),
    ];
    for (case, weapon, roll, expected) in CASES {
        assert_eq!(picked_from(&table, weapon, roll), expected, "{case}");
    }
}

/// A sync row of Percentage 1 whose spot is `distance` along the target's orientation turned by `angle_targ`.
fn spot(distance: f32, angle_targ: f32) -> Option<SyncRow> {
    Some(SyncRow {
        percentage: 1.0,
        distance,
        angle_targ,
    })
}

/// When a deathblow seeks a large creature's sync place, the deathblow command shall immediately answer the table of
/// the nearest spot under 1.5 m, the earlier on a tie, one inside the attacker's space at once.
/// [FindDeathblowSyncPlacement 0x006A3780: 0x006A379B, 0x006A37A5, 0x006A37D3, 0x006A37E1, 0x006A3865..0x006A38F4,
/// 0x006A3909]
#[test]
fn a_large_creatures_sync_place_is_its_nearest_spot_within_reach() {
    let none = Some(SyncRow {
        percentage: 0.0,
        distance: 2.0,
        angle_targ: 0.0,
    });
    let negative = Some(SyncRow {
        percentage: -1.0,
        distance: 2.0,
        angle_targ: 0.0,
    });
    let far = spot(-2.0, 0.0);
    // A spot on the line of the attacker 2 m up.
    let up = spot(2.0, 0.0);
    let two_up = Vec3::new(0.0, 2.0, 0.0);
    // The target at the origin looking along +y. (case, the attacker's place, its space, the five rows, the answer)
    #[rustfmt::skip]
    let cases: [(&str, Vec3, f32, [Option<SyncRow>; 5], u8); 22] = [
        ("the nearest of three", two_up, 0.1, [spot(1.0, 0.0), spot(1.8, 0.0), spot(2.2, 0.0), None, None], 2),
        ("within its own space: at once", two_up, 0.3, [spot(1.0, 0.0), spot(1.99, 0.0), up, None, None], 2),
        ("every spot too far", two_up, 0.3, [spot(0.1, 0.0), spot(0.2, 0.0), None, None, None], 0),
        ("a missing row ends the search", two_up, 0.3, [spot(0.1, 0.0), None, up, up, up], 0),
        ("a Percentage of 0 ends it, the best kept", two_up, 0.3, [spot(1.0, 0.0), none, up, up, up], 1),
        ("a missing row after the first", two_up, 0.1, [spot(1.5, 0.0), None, spot(2.0, 0.0), None, None], 1),
        ("a Percentage of 0 after the first", two_up, 0.1, [spot(1.5, 0.0), none, spot(2.0, 0.0), None, None], 1),
        ("a Percentage below 0 after the first", two_up, 0.1, [spot(1.5, 0.0), negative, up, None, None], 1),
        ("a missing first row", two_up, 0.1, [None, spot(2.0, 0.0), None, None, None], 0),
        ("a first Percentage of 0", two_up, 0.1, [none, spot(2.0, 0.0), None, None, None], 0),
        ("the third table", two_up, 0.1, [far, far, spot(2.0, 0.0), None, None], 3),
        ("the fifth table", two_up, 0.1, [far, far, far, far, spot(2.0, 0.0)], 5),
        ("the first table", two_up, 0.1, [spot(2.0, 0.0), far, far, far, far], 1),
        ("AngleTarg -90: along -x", -Vec3::X, 0.1, [spot(1.0, -90.0), None, None, None, None], 1),
        ("AngleTarg -90, the attacker at +x", Vec3::X, 0.1, [spot(1.0, -90.0), None, None, None, None], 0),
        ("AngleTarg 90: along +x", Vec3::X, 0.5, [spot(1.0, 90.0), None, None, None, None], 1),
        ("AngleTarg 90, the attacker at -x", -Vec3::X, 0.5, [spot(1.0, 90.0), None, None, None, None], 0),
        ("exactly 1.5 m off: out", Vec3::Y * SYNC_REACH, 0.1, [spot(0.0, 0.0), None, None, None, None], 0),
        ("1.4 m up: height counts", Vec3::Z * (SYNC_REACH - 0.1), 0.1, [spot(0.0, 0.0), None, None, None, None], 1),
        ("a tie keeps the earlier", two_up, 0.1, [spot(1.5, 0.0), spot(2.5, 0.0), None, None, None], 1),
        ("the later and nearer", two_up, 0.1, [spot(1.5, 0.0), spot(1.75, 0.0), None, None, None], 2),
        ("on a 0.5 space's edge: the exact one", two_up, 0.5, [spot(1.5, 0.0), spot(2.0, 0.0), None, None, None], 2),
    ];
    for (case, at, radius, rows, expected) in cases {
        assert_eq!(
            deathblow_position(at, radius, Vec3::ZERO, Vec3::Y, rows),
            expected,
            "{case}"
        );
    }
    // The spot is from the target's own place, along FromYawPitchRoll(-AngleTarg, 0, 0) of its orientation.
    let target = Vec3::new(10.0, 20.0, 0.0);
    let straight = [spot(1.0, 0.0), None, None, None, None];
    assert_eq!(
        deathblow_position(Vec3::new(10.0, 21.0, 0.0), 0.1, target, Vec3::Y, straight),
        1
    );
    assert_eq!(
        deathblow_position(Vec3::new(0.0, 1.0, 0.0), 0.1, target, Vec3::Y, straight),
        0
    );
    let turned = Quat::from_yaw_pitch_roll(-90.0, 0.0, 0.0).rotate(Vec3::Y);
    assert!((turned.x - 1.0).abs() < 1e-5 && turned.y.abs() < 1e-5, "{turned:?}");
}

/// When a deathblow starts at a creature of ValidDeathBlows 2, the deathblow command shall immediately seek its sync
/// place by the target's row of tables 118 to 122 and the attacker's space, 1 for none. [DeathblowStart 0x00745E10;
/// FindDeathblowSyncPlacement 0x006A3780; PersonalSpace 0x006A21A0]
#[test]
fn a_large_targets_sync_place_reads_its_row_and_the_attackers_space() {
    /// Fixture: the target's apr_base row, the one the sync tables hold; another large creature's with no sync rows;
    /// the attacker's.
    const LARGE: i32 = 7;
    const OTHER: i32 = 8;
    const ATTACKER_ROW: i32 = 2;
    /// The attacker's and the target's `PerSpace` 0.6, any other row 0.35; the sync tables' rows of the target: table
    /// 118's spot 1.5 m out, 119's 2.0 and so on by 0.5: the attacker 2 m out is 0.5 m from the first.
    const LARGE_TABLES: Tables = Tables {
        ints: &[
            (TABLE_APPEARANCE, "ValidDeathBlows", LARGE, 2),
            (TABLE_APPEARANCE, "ValidDeathBlows", OTHER, 2),
        ],
        floats: &[
            (TABLE_APPEARANCE, "PerSpace", ATTACKER_ROW, 0.6),
            (TABLE_APPEARANCE, "PerSpace", LARGE, 0.6),
            (TABLE_APPEARANCE, "PerSpace", ANY, 0.35),
            (FIRST_SYNC_TABLE, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE, "Distance", LARGE, 1.5),
            (FIRST_SYNC_TABLE + 1, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE + 1, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE + 1, "Distance", LARGE, 2.0),
            (FIRST_SYNC_TABLE + 2, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE + 2, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE + 2, "Distance", LARGE, 2.5),
            (FIRST_SYNC_TABLE + 3, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE + 3, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE + 3, "Distance", LARGE, 3.0),
            (FIRST_SYNC_TABLE + 4, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE + 4, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE + 4, "Distance", LARGE, 3.5),
        ],
        ..Tables::NONE
    };
    // (case, the target's row, the attacker's row, the placement)
    #[rustfmt::skip]
    const CASES: [(&str, i32, i32, i32); 3] = [
        ("within the attacker's 0.6: the first at once", LARGE, ATTACKER_ROW, 1),
        ("an attacker of 0.35: on to the exact second", LARGE, ATTACKER_ROW + 1, 2),
        ("a target row with no sync rows: none, made the first", OTHER, ATTACKER_ROW, 1),
    ];
    for (case, target_row, attacker_row, placement) in CASES {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::new(0.0, 2.0, 0.0));
        w.model_state_mut(a).unwrap().appearance = attacker_row;
        let t = w.add(ObjectType::Creature, "t", "t", 0, Vec3::ZERO);
        w.model_state_mut(t).unwrap().appearance = target_row;
        w.place_mut(t).unwrap().set_facing(0.0);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&LARGE_TABLES);
        let choice = deathblow_choice(&mut f.game, a, t, 0, false, Some((1, 1)), None, None, &mut || 0);
        assert_eq!(choice.placement, placement, "{case}");
    }
}
