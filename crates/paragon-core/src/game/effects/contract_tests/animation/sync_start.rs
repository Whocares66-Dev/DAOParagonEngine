//! What a sync half takes from its holder when it starts.

use super::sync_fixtures::*;
use super::*;
use crate::game::combat::deathblow::DWARF_APPEARANCE;
use crate::game::commands::DEATHBLOW;
use crate::world::resources::SyncRequests;

/// A dwarf offset a holder's record holds before a start.
const HELD_OFFSET: f32 = 2.0;

/// The engine integer 0's value by which a half asks that its holder be taken out of the others' way (0x006B92D4).
const UNCOLLIDE: i32 = 1;

/// The sync pairs' start of `e` on `holder`, with the pair's tables.
fn start_half(w: &mut World, holder: u32, e: &mut EffectData, notify: Notify) {
    rule(w, Some(&PAIR_ROWS), |f| {
        crate::game::effects::sync_pair::start(f.game.world, f.game.tables, holder, e, notify);
    });
}

/// What stands in the way of a start.
#[derive(Clone, Copy)]
enum Way {
    Clear,
    /// It lists an effect whose animation ranks at the priority given.
    Shows(i32),
    /// It lists a death-duration effect, which ranks 999 whatever it stores.
    ShowsADeath,
    /// It lists an effect that stores a priority and has no animation.
    ListsOneThatDoesNotRank,
    /// It has the command of the type under way, and a deathblow queued behind it.
    CarriesOut(i32),
    /// It has a deathblow queued and no command begun.
    DeathblowQueued,
    /// It is no object of the world.
    Missing,
}

/// One case of a start: what stands in the way, the half's ability and rank (its row's where none), whether the
/// holder's script is told, and whether its body is taken.
struct StartCase {
    case: &'static str,
    way: Way,
    ability: i32,
    rank: Option<i32>,
    told: bool,
    started: bool,
}

/// When a sync half that stands is applied with its holder told, the sync pairs shall immediately take its body for the
/// clip unless a top ranks higher, the half is not sync or a deathblow is under way.
/// [EffectsHolder::TryStartEffectAnimation 0x0079F180: 0x0079F193, 0x0079F1B6, 0x0079F1D0; IsNotDeathblowing
/// 0x006953C0; the notify byte at 0x007A12AE]
#[test]
fn a_standing_sync_half_takes_its_holders_body_at_once() {
    #[rustfmt::skip]
    let cases = [
        StartCase { case: "on an idle holder", way: Way::Clear, ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "not while applied again quietly", way: Way::Clear, ability: GRAB, rank: None, told: false, started: false },
        StartCase { case: "not for an effect that is not sync", way: Way::Clear, ability: NOT_SYNC, rank: None, told: true, started: false },
        StartCase { case: "not for a holder that is no object", way: Way::Missing, ability: GRAB, rank: None, told: true, started: false },
        StartCase { case: "not under an effect that ranks higher", way: Way::Shows(990), ability: GRAB, rank: None, told: true, started: false },
        StartCase { case: "under one that ranks the same", way: Way::Shows(989), ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "under one that ranks lower", way: Way::Shows(981), ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "not under a death", way: Way::ShowsADeath, ability: GRAB, rank: None, told: true, started: false },
        StartCase { case: "a half ranking 999 under a death", way: Way::ShowsADeath, ability: GRAB, rank: Some(DEATH_PRIORITY), told: true, started: true },
        StartCase { case: "one that does not rank is no top", way: Way::ListsOneThatDoesNotRank, ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "not while it carries out a deathblow", way: Way::CarriesOut(DEATHBLOW), ability: GRAB, rank: None, told: true, started: false },
        StartCase { case: "a deathblow queued and not begun", way: Way::DeathblowQueued, ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "an attack under way, a deathblow behind", way: Way::CarriesOut(ATTACK), ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "a wait under way", way: Way::CarriesOut(WAIT), ability: GRAB, rank: None, told: true, started: true },
    ];
    for StartCase {
        case,
        way,
        ability,
        rank,
        told,
        started,
    } in cases
    {
        let mut w = World::default();
        let ogre = pair_creature(&mut w, Vec3::ZERO);
        let victim = pair_creature(&mut w, Vec3::ZERO);
        let mut holder = victim;
        let shown = |priority: i32, animation: i32| EffectData {
            priority,
            animation,
            ..half(SHOWN_ID, KNOCKDOWN, ogre, 0, OBJECT_INVALID)
        };
        match way {
            Way::Clear => {}
            Way::Shows(priority) => w.effects_mut(victim).unwrap().push(shown(priority, 148)),
            Way::ShowsADeath => w.effects_mut(victim).unwrap().push(EffectData {
                duration_type: DURATION_DEATH,
                ..shown(0, 148)
            }),
            Way::ListsOneThatDoesNotRank => w.effects_mut(victim).unwrap().push(shown(995, 0)),
            Way::CarriesOut(kind) => {
                let o = w.orders_mut(victim).unwrap();
                o.current = Some(command(kind));
                o.commands.push_back(command(DEATHBLOW));
            }
            Way::DeathblowQueued => w.orders_mut(victim).unwrap().commands.push_back(command(DEATHBLOW)),
            Way::Missing => holder = GONE,
        }
        let mut e = half(VICTIMS, TYPE_GRABBED, ogre, ability, victim);
        if let Some(priority) = rank {
            e.priority = priority;
        }
        let notify = if told { Notify::Told } else { Notify::Quiet };
        start_half(&mut w, holder, &mut e, notify);
        assert_eq!(e.took(Taken::Clip), started, "{case}");
    }
    // A holder that is no creature: its slot 0x70 does nothing.
    let mut w = World::default();
    let ogre = pair_creature(&mut w, Vec3::ZERO);
    w.model_state_mut(ogre).unwrap().appearance = TREE_APPEARANCE;
    let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
    let mut e = half(VICTIMS, TYPE_GRABBED, ogre, GRAB, door);
    start_half(&mut w, door, &mut e, Notify::Told);
    assert_eq!(taken(&e), (false, false, false), "a placeable holder");
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty(), "a placeable holder");
}

/// Who made the half that is started.
#[derive(Clone, Copy)]
enum Maker {
    /// Another creature, whose appearance row is the one given.
    Creature(i32),
    /// The holder itself, whose appearance names a tree.
    Holder,
    /// A placeable whose appearance row names a tree.
    Placeable,
}

/// One case of what a start takes: who made it, its engine integers 0 and 3, and the marks (clip, tree, controller).
struct TakeCase {
    case: &'static str,
    maker: Maker,
    int0: i32,
    int3: i32,
    marks: (bool, bool, bool),
}

/// When a sync half is started on a creature, the sync pairs shall immediately mark taken the clip, the creator's sync
/// tree where it names one, and its controller where engine integer 0 is 1.
/// [CCCreature::SEffectsHolder_OnSyncEffectApplied 0x006B9170: 0x006B9217, 0x006B92C6, 0x006B92DE; GetSyncTreeName
/// 0x006A51C0]
#[test]
fn a_started_sync_half_marks_what_it_takes_of_its_holder() {
    #[rustfmt::skip]
    let cases = [
        TakeCase { case: "the clip, and a tree its maker names", maker: Maker::Creature(TREE_APPEARANCE), int0: 0, int3: 0, marks: (true, true, false) },
        TakeCase { case: "no tree of a maker naming an empty one", maker: Maker::Creature(EMPTY_TREE_APPEARANCE), int0: 0, int3: 0, marks: (true, false, false) },
        TakeCase { case: "no tree of a maker with no row", maker: Maker::Creature(0), int0: 0, int3: 0, marks: (true, false, false) },
        TakeCase { case: "no tree for the half its holder made", maker: Maker::Holder, int0: 0, int3: 0, marks: (true, false, false) },
        TakeCase { case: "no tree of a maker that is no creature", maker: Maker::Placeable, int0: 0, int3: 0, marks: (true, false, false) },
        TakeCase { case: "the controller where integer 0 is 1", maker: Maker::Creature(TREE_APPEARANCE), int0: UNCOLLIDE, int3: 0, marks: (true, true, true) },
        TakeCase { case: "not the controller for any other value", maker: Maker::Creature(0), int0: 2, int3: 0, marks: (true, false, false) },
        TakeCase { case: "the clip of a half not to be placed", maker: Maker::Creature(0), int0: 0, int3: 1, marks: (true, false, false) },
        TakeCase { case: "its own half not to be placed", maker: Maker::Holder, int0: UNCOLLIDE, int3: 1, marks: (true, false, true) },
    ];
    for TakeCase {
        case,
        maker,
        int0,
        int3,
        marks,
    } in cases
    {
        let mut w = World::default();
        let holder = pair_creature(&mut w, Vec3::ZERO);
        w.model_state_mut(holder).unwrap().appearance = TREE_APPEARANCE;
        let other = pair_creature(&mut w, Vec3::ZERO);
        let creator = match maker {
            Maker::Creature(appearance) => {
                w.model_state_mut(other).unwrap().appearance = appearance;
                other
            }
            Maker::Holder => holder,
            Maker::Placeable => {
                let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
                w.model_state_mut(door).unwrap().appearance = TREE_APPEARANCE;
                door
            }
        };
        let before = w.object_records(holder).unwrap();
        let mut e = EffectData {
            engine: DataArrays::from(Lists {
                ints: vec![int0, 0, 0, int3],
                ..Default::default()
            }),
            ..half(VICTIMS, TYPE_GRABBED, creator, GRAB, other)
        };
        start_half(&mut w, holder, &mut e, Notify::Told);
        assert_eq!(taken(&e), marks, "{case}");
        if marks.2 {
            assert_eq!(controller_counts(&w, holder), 0, "{case}: no sweep meets it");
            assert!(
                placed_by_root_motion(&w, holder),
                "{case}: placed by its root motion alone"
            );
        } else {
            assert_eq!(
                w.object_records(holder).unwrap(),
                before,
                "{case}: left among the others"
            );
        }
    }
}

/// When a sync half is started on a creature, the sync pairs shall immediately stop its own root motion's easing,
/// inside the call, leaving nothing for a later frame to clear over the clip that follows. [OnSyncEffectApplied
/// 0x006B9170: 0x006B9229 to 0x006B9237, before the clip at 0x006B9251]
#[test]
fn a_started_sync_half_stops_its_holders_easing_before_the_clip() {
    let mut w = World::default();
    let holder = pair_creature(&mut w, Vec3::ZERO);
    let other = pair_creature(&mut w, Vec3::ZERO);
    w.creature_data_mut(holder).root_motion.run_without_clip();
    w.creature_data_mut(other).root_motion.run_without_clip();
    let mut grabbed = half(1, TYPE_GRABBED, other, GRAB, holder);
    start_half(&mut w, holder, &mut grabbed, Notify::Told);
    assert!(
        !w.creature_data(holder).root_motion.is_lunging(),
        "the holder's lunge is over"
    );
    assert!(w.creature_data(other).root_motion.is_lunging(), "only the holder's");
    assert!(
        w.ecs().resource::<SyncRequests>().0.is_empty(),
        "nothing left for later"
    );
}

/// One case of the dwarf offset: the holder made the half, its engine integer 3, the partner is a dwarf, the offset
/// after.
struct OffsetCase {
    case: &'static str,
    made_by_holder: bool,
    int3: i32,
    dwarf: bool,
    after: f32,
}

/// When a creature's own sync half that asks not to be placed is started, the sync pairs shall immediately set its
/// dwarf offset to the table's against a dwarf partner and to 1.0 against any other. [OnSyncEffectApplied 0x006B9170,
/// 0x006B9267 to 0x006B9291]
#[test]
fn a_makers_unplaced_half_sets_its_dwarf_offset() {
    #[rustfmt::skip]
    let cases = [
        OffsetCase { case: "its maker's, against no dwarf", made_by_holder: true, int3: 1, dwarf: false, after: 1.0 },
        OffsetCase { case: "its maker's, against a dwarf", made_by_holder: true, int3: 1, dwarf: true, after: GRAB_DWARF_OFFSET },
        OffsetCase { case: "not the other half's holder's", made_by_holder: false, int3: 1, dwarf: true, after: HELD_OFFSET },
        OffsetCase { case: "not for a half that is placed", made_by_holder: true, int3: 0, dwarf: true, after: HELD_OFFSET },
    ];
    for OffsetCase {
        case,
        made_by_holder,
        int3,
        dwarf,
        after,
    } in cases
    {
        let mut w = World::default();
        let holder = pair_creature(&mut w, Vec3::ZERO);
        let other = pair_creature(&mut w, Vec3::ZERO);
        if dwarf {
            w.model_state_mut(other).unwrap().appearance = DWARF_APPEARANCE;
        }
        w.sync_align_mut(holder).unwrap().set_dwarf_offset(HELD_OFFSET);
        let maker = if made_by_holder { holder } else { other };
        let mut e = EffectData {
            engine: DataArrays::from(Lists {
                ints: vec![0, 0, 0, int3],
                ..Default::default()
            }),
            ..half(1, TYPE_GRABBING, maker, GRAB, other)
        };
        start_half(&mut w, holder, &mut e, Notify::Told);
        let offset = w.sync_align(holder).and_then(|s| s.record()).map(|r| r.dwarf_offset);
        assert_eq!(offset, Some(after), "{case}");
    }
}

#[test]
fn paralysis_breaks_a_grab_and_restores_collision_before_the_command_ends() {
    use crate::game::effects::animation::{begin_execute_effect, effect_exit_step, executing_effect, show_top_effect};
    use crate::game::effects::sync_pair::taken_over_by_its_command;

    let mut w = world_with_commands();
    let ogre = pair_creature(&mut w, Vec3::ZERO);
    let victim = pair_creature(&mut w, Vec3::ZERO);
    let mut grab = half(VICTIMS, TYPE_GRABBED, ogre, GRAB, victim);
    grab.engine.set_int(0, UNCOLLIDE); // monster_talent_ogre.ncs, GRABBED
    start_half(&mut w, victim, &mut grab, Notify::Told);
    w.effects_mut(victim).unwrap().push(grab);
    assert!(update_execute_effect(&mut w, victim));
    assert!(begin_execute_effect(&mut w, victim));
    let show = |w: &mut World| rule(w, Some(&PAIR_ROWS), |f| show_top_effect(&mut f.game, victim));
    show(&mut w);
    taken_over_by_its_command(&mut w.effects_mut(victim).unwrap().list[0], false);
    assert_eq!(controller_counts(&w, victim), 0);
    assert!(placed_by_root_motion(&w, victim));

    let mage = pair_creature(&mut w, Vec3::X);
    let next = EffectData {
        priority: PARALYZE_PRIORITY,
        ..held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, mage, SHOWN_ID)
    };
    w.effects_mut(victim).unwrap().push(next);
    show(&mut w);
    assert!(executing_effect(&w, victim));
    assert!(!holds(&w, victim, VICTIMS));
    assert_eq!(controller_counts(&w, victim), 1);
    assert!(!placed_by_root_motion(&w, victim));

    // Completing the command must not restore collision a second time.
    let mut step = w.orders(victim).unwrap().sub_actions.kept_effect().unwrap().clone();
    w.effects_mut(victim).unwrap().clear();
    step.data.set_flag(0, 1);
    assert!(effect_exit_step(&mut w, &PAIR_ROWS, victim, &mut step));
    assert_eq!(controller_counts(&w, victim), 1);
    assert!(!placed_by_root_motion(&w, victim));
}
