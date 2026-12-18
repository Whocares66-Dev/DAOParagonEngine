use super::timing::{cast_command_seconds_of, trees_or_appearance};
use super::{Caster, Host};
use crate::scripting::ScriptTrace;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{clip_events, tree_file};
use crate::scripting::performer::effects::ability_impacts_of;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::animation::clip_events::{ClipEvent, ClipEventBody, ClipEventKind, ClipEvents, hand_out_clip_events};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World;

use paragon_core::game::carry_out::Answer;
use paragon_core::game::cast::use_ability::{CastPhase, Casting};
use paragon_core::game::commands::CLEARED;
use paragon_core::game::commands::COMMAND_COMPLETE;
use paragon_core::game::commands::CommandData;
use paragon_core::game::commands::EXECUTE_EFFECT;
use paragon_core::game::commands::SUCCESSFUL;
use paragon_core::game::commands::USE_ABILITY;
use paragon_core::world::state::object::ObjectType;

struct OwnCast {
    command: f32,
    impacts: Vec<(f32, String)>,
}

/// Sub-action 37 measures the requested row before Play resolves its replacement. Read the marks
/// from the selected file in the same ordered trees, including the weapon set (#304).
fn own_cast_timing(
    install: &paragon_assets::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> Option<OwnCast> {
    let tree = tree.or_else(|| crate::scripting::approach::clip_tree_of(world, object))?;
    let trees = &*trees_or_appearance(install, trees, tree);
    let file = tree_file(install, trees, row)?;
    let command = cast_command_seconds_of(install, talks, world, object, row, Some(tree), Some(trees));
    Some(OwnCast {
        command,
        impacts: ability_impacts_of(install, &file),
    })
}

fn install() -> Option<std::sync::Arc<paragon_assets::Index>> {
    crate::test_support::install()
}

fn use_command(world: &mut World, ability: i32) -> (u32, u32) {
    let area = world.add(
        ObjectType::Area,
        "a",
        "a",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let caster = world.add(ObjectType::Creature, "caster", "", area, paragon_core::math::Vec3::ZERO);
    let target = world.add(
        ObjectType::Creature,
        "target",
        "",
        area,
        Vec3::new(1.0, 0.0, 0.0).core(),
    );
    start_use(world, caster, target, ability);
    (caster, target)
}

fn start_use(world: &mut World, caster: u32, target: u32, ability: i32) -> u64 {
    world.add_command(
        caster,
        CommandData {
            kind: USE_ABILITY,
            ints: vec![ability],
            objects: vec![target],
            ..CommandData::default()
        },
    );
    world.start_next(caster, &paragon_core::game::NoTables).unwrap().id
}

/// A caster with Overwhelm (90129, CastAnim 0) under way at a target, its use at the cast.
fn casting(world: &mut World) -> (u32, u32, Casting) {
    casting_for(world, 90129)
}

fn casting_for(world: &mut World, ability: i32) -> (u32, u32, Casting) {
    let (caster, target) = use_command(world, ability);
    let command = world.orders(caster).unwrap().current.as_ref().unwrap().id;
    let state = Casting {
        command,
        ability,
        target,
        point: CoreVec3::ZERO,
        vector: CoreVec3::ZERO,
        item: paragon_core::scripting::value::OBJECT_INVALID,
        row: paragon_core::game::combat::ability::AbilityRow::default(),
        reach: Some(1.0),
        melee: true,
        stance: None,
        moves: paragon_core::game::combat::ability::UseMoves {
            approach: true,
            turn: true,
        },
        conjure: 0.0,
        conjure_effect: 0,
        conjure_speed: 1.0,
        turning: false,
        aim_fire: false,
        timeout: None,
        // The first run delivers CAST_START, then a direct impact for CastAnim 0 (0x007A7440).
        phase: CastPhase::Approach,
    };
    (caster, target, state)
}

/// `run` over the script functions with a host whose body has no clips, as the command step's host builds it
/// (commands.rs, `CommandHost::using`).
fn hosted<T>(
    world: &mut World,
    install: &paragon_assets::Index,
    run: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>, &mut Host<'_, '_>) -> T,
) -> T {
    hosted_on(world, install, None, run)
}

fn hosted_on<T>(
    world: &mut World,
    install: &paragon_assets::Index,
    performer: Option<&mut Performer>,
    run: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>, &mut Host<'_, '_>) -> T,
) -> T {
    let (cache, mut trace) = (crate::scripting::ScriptCache::default(), ScriptTrace::default());
    let at = Transform::default();
    let mut walker = crate::world::level::Walker::default();
    let mut body = Caster {
        at: &at,
        tree: None,
        walker: &mut walker,
        performer,
        drawing: None,
    };
    let mut host = Host {
        ground: None,
        now: world.clock().now as f32,
        ms: 16.0,
        install,
        talks: None,
        trace: &mut trace,
        log: false,
        body: &mut body,
    };
    crate::scripting::with_world_functions(world, install, &cache, None, |f| run(f, &mut host))
}

/// One run of the use's cast step (sub-action 8) where the use is still its owner's command: the state while it is
/// on the list (its last step done too: finished, waiting for the next step's head), none once a failure ended it
/// or the command is no longer the use's (its list let go: nothing runs).
fn frame(world: &mut World, install: &paragon_assets::Index, object: u32, mut state: Casting) -> Option<Casting> {
    let current = world.orders(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
    if current != Some(state.command) || world.finished(object) && matches!(state.phase, CastPhase::Done) {
        return (current == Some(state.command)).then_some(state);
    }
    let answer = hosted(world, install, |f, host| {
        state.cast_run(&mut f.game, host, object, 0, &mut 0)
    });
    if let Answer::Failed(status) = answer {
        world.complete(&paragon_core::game::NoTables, object, status);
        return None;
    }
    Some(state)
}

/// A script machine with one script under every name: it keeps the handled event's ints 0 and 1 in its object's
/// locals `i0` and `i1`.
struct KeepsEventInts(std::sync::Arc<paragon_core::scripting::machine::Script>);

impl paragon_core::scripting::events::Scripts for KeepsEventInts {
    fn load(&mut self, _name: &str) -> Option<std::sync::Arc<paragon_core::scripting::machine::Script>> {
        Some(self.0.clone())
    }
}

impl paragon_core::scripting::delivery::ScriptHost for KeepsEventInts {
    fn with(
        &self,
        run: &mut dyn FnMut(&mut dyn paragon_core::scripting::events::Scripts, &dyn paragon_core::world::game::Data),
    ) {
        run(&mut Self(self.0.clone()), &paragon_core::game::NO_TABLES);
    }
}

/// Installs [`KeepsEventInts`] and gives `object` a script and the two locals it keeps, so an event delivered to it
/// inside a call (a command's COMMAND_COMPLETE at its end) leaves its type and status in the object's locals.
fn keep_event_ints(world: &mut World, object: u32) {
    use paragon_core::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_INTEGER, SET_LOCAL_INT};
    use paragon_core::scripting::machine::{Op, Script};
    use paragon_core::scripting::value::Value;
    let mut ops = Vec::new();
    for i in 0..2 {
        ops.extend([
            Op::Const(Value::Int(i)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
            Op::Const(Value::String(format!("i{i}").into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
        ]);
    }
    ops.push(Op::Retn);
    world.set_script_host(std::sync::Arc::new(KeepsEventInts(std::sync::Arc::new(
        Script::assemble("keeps", ops),
    ))));
    let state = world.script_state_mut(object).unwrap();
    state.script = "keeps".into();
    // The two ints declared, as the object's template declares its variables: SetLocalInt keeps a declared name
    // alone.
    for i in 0..2 {
        state.locals.ints.declare(format!("i{i}"), 0);
    }
}

/// The ints 0 and 1 of the event `object`'s script last handled ([`keep_event_ints`]).
fn kept_event_ints(world: &World, object: u32) -> (Option<i32>, Option<i32>) {
    let ints = &world.script_state(object).unwrap().locals.ints;
    (ints.get("i0").copied(), ints.get("i1").copied())
}

/// The events due now, as the next frame's dispatcher takes them: (kind, ints).
fn due(world: &mut World) -> Vec<(i32, Vec<i32>)> {
    std::iter::from_fn(|| world.next_due_to())
        .map(|(_, q)| (q.event.kind, q.event.data.ints().to_vec()))
        .collect()
}

/// Finishing a cast with no animation does not call StopMovement. The following command end
/// requests a stop but leaves the route and the walk grid alone (0x00746D41, 0x00746A1D).
#[test]
fn finishing_an_instant_cast_does_not_request_an_obstacle() {
    let Some(install) = install() else { return };
    let mut world = World::default();
    let (caster, _, mut state) = casting(&mut world);
    hosted(&mut world, &install, |f, host| {
        state.cast_run(&mut f.game, host, caster, 0, &mut 0);
        assert!(matches!(state.phase, CastPhase::Done));
        assert!(!host.body.walker.obstacle_due);
    });
}

#[test]
fn a_use_with_no_cast_anim_is_current_when_its_impact_runs() {
    let Some(install) = install() else { return };
    let mut world = World::default();
    let (caster, _, state) = casting(&mut world);
    // The frame of the cast: the impact queued, the use still current, no COMMAND_COMPLETE yet.
    let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
    assert!(matches!(state.phase, CastPhase::Done));
    assert_eq!(
        world.orders(caster).unwrap().current.as_ref().map(|c| c.kind),
        Some(USE_ABILITY)
    );
    let events = due(&mut world);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, paragon_core::game::combat::ability::ABILITY_CAST_IMPACT);
    // The impact's script queues ExecuteEffect in front (slot 0x1C, add behaviour 2): the use is cleared under it.
    let execute = CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..CommandData::default()
    };
    paragon_core::game::commands::queue::queue_command_front(&mut world, caster, execute, 2);
    // The next step's head finds it cleared: nothing to end.
    world.advance_step(&paragon_core::game::NoTables);
    assert!(frame(&mut world, &install, caster, state).is_none());
    let completes: Vec<_> = due(&mut world)
        .into_iter()
        .filter(|(kind, _)| *kind == COMMAND_COMPLETE)
        .collect();
    assert_eq!(completes.len(), 1);
    assert_eq!(completes[0].1[..2], [USE_ABILITY, CLEARED]);
}

/// A spell mark needs no scene nodes. The real client pass still owns dispatch and the shot queue.
struct CastBody;

impl ClipEventBody for CastBody {
    fn current_ability_clip(&self, _: &paragon_core::world::World, _: u32, _: &str) -> bool {
        true
    }
    fn show_node(&mut self, _: u32, _: &str, _: bool) {}
    fn set_head_node(&mut self, _: u32, _: &str, _: bool) -> bool {
        false
    }
    fn movement_animation_hears(&mut self, _: &ClipEvent) {}
    fn blend_start(&mut self, _: u32, _: &str) {}
    fn say(&mut self, _: String) {}
}

fn raise_mark(game: &mut paragon_core::game::Game<'_>, caster: u32, file: &str, mark: &paragon_assets::ClipEvent) {
    paragon_core::world::objects::scene::set_visible(game, caster, true, 0.0);
    assert!(game.world.visible_order().contains(&caster));
    game.world.ecs_mut().resource_mut::<ClipEvents>().raise(ClipEvent {
        owner: caster,
        kind: ClipEventKind::of(mark.id),
        clip: file.into(),
        text: mark.text.as_str().into(),
    });
}

fn hand_out_mark(game: &mut paragon_core::game::Game<'_>, caster: u32, file: &str, mark: &paragon_assets::ClipEvent) {
    raise_mark(game, caster, file, mark);
    hand_out_clip_events(game, &mut CastBody);
    assert_eq!(game.world.ecs().resource::<ClipEvents>().waiting(), 0);
}

/// `CCCreature::OnAnimEventProjectileLoad` (0x006B6F60 at 0x006B729A): the projectile's making, the clip's event 9,
/// hands the caster's cast record on (its resistance is what the impact the launch makes carries), before the
/// launch's own step.
#[test]
fn a_projectile_load_hands_the_cast_record_on() {
    use paragon_core::game::combat::CastRecord;
    use paragon_core::game::effects::projectiles::Phase;

    const ARCANE_BOLT: i32 = 200254;
    const CLIP: &str = "mh_c.stf_spl_d_cst.ani";
    let Some(install) = install() else { return };
    let mut world = World::default();
    let (caster, target) = use_command(&mut world, ARCANE_BOLT);
    let record = CastRecord {
        ability: ARCANE_BOLT,
        target,
        resistance: 3,
        ..CastRecord::RESET
    };
    world.creature_mut(caster).unwrap().cast = record;
    let track = clip_events(&install, CLIP).unwrap();
    let mut marks = track.iter().filter(|m| matches!(m.id, 9 | 10));
    let load = marks.next().unwrap();
    let fire = marks.next().unwrap();
    assert_eq!((load.id, fire.id), (9, 10));
    assert!(load.time < fire.time);
    hosted(&mut world, &install, |f, _| {
        assert!(f.game.world.loaded_shots(caster).unwrap().queue.is_empty());
        hand_out_mark(&mut f.game, caster, CLIP, load);
        let loaded = f.game.world.loaded_shots(caster).unwrap();
        assert_eq!(loaded.queue.len(), 1);
        assert!(loaded.look_loaded, "the look-at's loaded set");
        let id = loaded.queue[0];
        let shot = f.game.world.projectile(id).unwrap();
        assert_eq!((shot.phase, shot.ability), (Phase::Held, Some(record)));
        assert_eq!(f.game.world.creature(caster).unwrap().cast, CastRecord::RESET);

        hand_out_mark(&mut f.game, caster, CLIP, fire);
        assert!(f.game.world.loaded_shots(caster).unwrap().queue.is_empty());
        assert_eq!(f.game.world.projectile(id).unwrap().phase, Phase::Flying);
    });
}

/// Sub-action 8 fails a `Range` 0 use with -1, before CAST_START, where its creature target is out of striking
/// reach (0x007A74FE-0x007A7553, `InStrikingReach` 0x006A3DC0).
#[test]
fn a_melee_use_out_of_striking_reach_fails_before_its_cast_start() {
    let Some(install) = install() else { return };
    let mut world = World::default();
    let (caster, target, state) = casting(&mut world);
    keep_event_ints(&mut world, caster);
    world.place_mut(target).unwrap().position = Vec3::new(10.0, 0.0, 0.0).core();
    let mut state = state;
    let answer = hosted(&mut world, &install, |f, host| {
        state.cast(&mut f.game, host, caster, &mut 0)
    });
    assert_eq!(answer, Answer::Failed(-1));
    // The runner ends the command with the step's answer (`StepCommands` 0x0073D436).
    world.complete(&paragon_core::game::NoTables, caster, -1);
    let events = due(&mut world);
    assert!(
        events
            .iter()
            .all(|(kind, _)| *kind != paragon_core::game::combat::ability::ABILITY_CAST_START)
    );
    // Its COMMAND_COMPLETE ran inside the end (`RunEventScript` at 0x00743EFA): the handler saw the type and
    // status.
    assert_eq!(
        kept_event_ints(&world, caster),
        (Some(USE_ABILITY), Some(-1)),
        "the use completed"
    );
}

/// The bear's Rage marks an impact at 1.25 s. A creature whose current trees lack that clip
/// cannot get its impact from a second lookup on the bear's appearance.
#[test]
fn cast_impacts_come_only_from_the_current_trees() {
    let Some(install) = install() else { return };
    let world = World::default();
    let bear = crate::world::level::ClipTree {
        appearance: 9,
        gender: 1,
    };
    let rage = 2023;
    let original = own_cast_timing(&install, None, &world, 1, rage, Some(bear), None).unwrap();
    assert!((original.impacts[0].0 - 1.25).abs() < 0.1);
    let empty = paragon_core::animation::trees::TreeSet::default();
    assert!(own_cast_timing(&install, None, &world, 1, rage, Some(bear), Some(&empty)).is_none());
}

/// #304: a hurlock with mace and shield (apr_base 16, WS.anb) has its talents' cast rows in its weapon set's tree,
/// as vanilla's casts show (Eluvian, Arl Eamon's estate): Shield Bash (CastAnim 147, `sw_tal_sbash` 1.567 s) began
/// at 4.17 s, struck at 5.15 s and ended at 5.44 s; Assault (2001, `sw_tal_aslt` 3.433 s) began at 4.14 s, struck
/// at 4.74, 5.37, 5.96 and 6.57 s and ended at 6.91 s. Both commands last four fifths of the clip (sub-action 37,
/// 0x007A44AE), the impacts at the clip's events 7. Without the weapon set's tree both lasted -0.8 s and struck
/// once at once.
#[test]
fn a_hurlocks_talents_are_timed_by_its_weapon_sets_clips() {
    let Some(install) = install() else { return };
    let world = World::default();
    // A hurlock whose weapon set is WS: its appearance's trees and WS.anb after them (`built_trees`).
    let hurlock = crate::world::level::ClipTree {
        appearance: 16,
        gender: 1,
    };
    let mut with_ws = crate::creature::trees::appearance_set(&install, 16, 1);
    with_ws.apply(paragon_core::animation::trees::APPLY, "WS.anb", None);
    let bash =
        own_cast_timing(&install, None, &world, 1, 147, Some(hurlock), Some(&with_ws)).expect("WS.anb's talent_charge");
    assert!((bash.command - 1.253).abs() < 0.01, "{}", bash.command);
    assert_eq!(bash.impacts.len(), 1);
    assert!((bash.impacts[0].0 - 0.967).abs() < 0.01, "{:?}", bash.impacts);
    let assault = own_cast_timing(&install, None, &world, 1, 2001, Some(hurlock), Some(&with_ws))
        .expect("WS.anb's talent_flurry");
    assert!((assault.command - 2.746).abs() < 0.01, "{}", assault.command);
    let expected = [0.60, 1.23, 1.80, 2.43];
    assert_eq!(assault.impacts.len(), expected.len(), "{:?}", assault.impacts);
    for ((got, _), want) in assault.impacts.iter().zip(expected) {
        assert!((got - want).abs() < 0.02, "{:?}", assault.impacts);
    }
    // Without its weapon set (the trees apr_base gives alone) the row is missing: the -1 s node, no clip.
    let bare = crate::creature::trees::appearance_set(&install, 16, 1);
    assert!(
        own_cast_timing(&install, None, &world, 1, 147, Some(hurlock), Some(&bare)).is_none_or(|own| own.command < 0.0)
    );
}

/// First PlayAnimation tick after CAST_START. The carrier uses a snapshot while
/// InstallData resolves root clips through the creature's live drawing.
fn cast_motion(
    install: &paragon_assets::Index,
    ability: i32,
    previous: Option<i32>,
) -> paragon_core::ai::movement::root_motion::Record {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    let mut world = World::default();
    let (caster, _, mut state) = casting_for(&mut world, ability);
    state.phase = CastPhase::Stance;
    state.row = paragon_core::game::combat::ability::AbilityRow::read(&data, ability).unwrap();
    let row = state.row.cast_anim;
    let body = crate::world::level::ClipTree {
        appearance: 16,
        gender: 1,
    };
    let mut trees = crate::creature::trees::appearance_set(install, body.appearance, body.gender);
    trees.apply(paragon_core::animation::trees::APPLY, "WS.anb", None);
    let file = tree_file(install, &trees, row).unwrap();
    let seconds = paragon_data::animation_clips::read_clip(install, &file).unwrap().length;
    let performer = || {
        let mut p = Performer::new(AnimationNodeIndex::new(0), default());
        p.clips.follow(&trees, |_, _| None);
        p.clips.insert(row, (AnimationNodeIndex::new(1), seconds));
        p
    };
    world.insert_part(caster, PlayingRows::default());
    let holder = world.entity_of(caster).unwrap();
    world
        .ecs_mut()
        .spawn((crate::scripting::Draws(holder), body, performer()));
    if let Some(old) = previous {
        paragon_core::animation::play::begin_root_motion(&mut world, &data, caster, old, 1.0);
        assert_eq!(world.creature(caster).unwrap().root_motion.clip_row(), Some(old));
    }
    hosted_on(&mut world, install, Some(&mut performer()), |f, host| {
        host.body.tree = Some(body);
        let answer = state.cast_run(&mut f.game, host, caster, 0, &mut 0);
        assert_eq!(answer, Answer::GoingOn);
        assert_eq!(f.game.world.playing(caster), Some(row));
    });
    std::mem::take(&mut world.creature_mut(caster).unwrap().root_motion)
}

/// UseAbility queues PlayAnimation (0x007A7440). Its Play at 0x007A45AA starts
/// mh_c.sw_tal_sbash.gad, which moves the actor 0.68 m in its first second.
#[test]
fn cast_motion_shield_bash_advances_the_creature() {
    let Some(install) = install() else { return };
    let mut motion = cast_motion(&install, 617, None);
    assert_eq!(motion.clip_row(), Some(147));
    let place = motion.update(1000).unwrap().place.unwrap();
    assert!((place.length() - 0.68).abs() < 0.01, "{place:?}");
}

/// Assault's clip has no gob track. RootMotion::Start (0x00A65BD0) drops the
/// previous clip even if its motion has time left.
#[test]
fn cast_motion_assault_releases_an_unfinished_bash() {
    let Some(install) = install() else { return };
    let motion = cast_motion(&install, 38, Some(147));
    assert!(!motion.is_root_motion_clip_held());
}

/// One client pass can receive several hits. Assault's four marks must stay in order and fire once each.
#[test]
fn a_delayed_hand_out_delivers_all_four_assault_hits() {
    use paragon_core::game::combat::ability::{ABILITY_CAST_IMPACT, AbilityRow};
    const ASSAULT: i32 = 38;
    let Some(install) = install() else { return };
    let data = crate::scripting::install_data::InstallData::new(&install, None);
    let row = AbilityRow::read(&data, ASSAULT).unwrap();
    assert_eq!(row.cast_anim, 2001);
    let mut trees = crate::creature::trees::appearance_set(&install, 16, 1);
    trees.apply(paragon_core::animation::trees::APPLY, "WS.anb", None);
    let file = tree_file(&install, &trees, row.cast_anim).unwrap();
    let track = clip_events(&install, &file).unwrap();
    let mut world = World::default();
    let (caster, target) = use_command(&mut world, ASSAULT);
    let record = &mut world.creature_mut(caster).unwrap().cast;
    record.ability = ASSAULT;
    record.target = target;
    hosted(&mut world, &install, |f, _| {
        for mark in track.iter().filter(|m| m.id == 7) {
            raise_mark(&mut f.game, caster, &file, mark);
        }
        assert_eq!(f.game.world.ecs().resource::<ClipEvents>().waiting(), 4);
        assert!(due(f.game.world).is_empty());
        hand_out_clip_events(&mut f.game, &mut CastBody);
        assert_eq!(f.game.world.ecs().resource::<ClipEvents>().waiting(), 0);
        let hits: Vec<_> = due(f.game.world)
            .into_iter()
            .filter(|(kind, _)| *kind == ABILITY_CAST_IMPACT)
            .map(|(_, ints)| (ints[0], ints[2], ints[3]))
            .collect();
        assert_eq!(hits, [1, 2, 3, 4].map(|hit| (ASSAULT, hit, 1)));
    });
}

/// A cleared use plays pause (0x00746D07). When the replacement casts in the same
/// frame, showing that pause later must not overwrite the new main clip.
#[test]
fn cancelling_then_casting_in_one_frame_shows_the_replacement_clip() {
    use crate::creature::clipset::ClipSet;
    use crate::scripting::performer::clips::RowAssets;
    use crate::scripting::performer::play_rows::{Shown, show_played};
    use crate::world::level::{ClipRest, ClipTree, Install};
    use bevy::ecs::system::{RunSystemOnce, SystemState};
    use paragon_core::game::combat::ability::AbilityRow;

    let Some(install) = install() else { return };
    let data = crate::scripting::install_data::InstallData::new(&install, None);
    let mut world = World::default();
    let (caster, target, mut state) = casting_for(&mut world, 617); // Shield Bash
    let ecs = world.ecs_mut();
    ecs.insert_resource(Install(install.clone()));
    ecs.init_resource::<Shown>();
    ecs.init_resource::<Assets<AnimationGraph>>();
    ecs.init_resource::<Assets<AnimationClip>>();
    ecs.init_resource::<crate::audio::creature_sound::ClipNames>();
    ecs.init_resource::<crate::creature::anim::ClipCache>();
    let idle = ecs
        .resource_mut::<Assets<AnimationClip>>()
        .add(AnimationClip::default());
    let (graph, pause) = AnimationGraph::from_clip(idle);
    let graph = AnimationGraphHandle(ecs.resource_mut::<Assets<AnimationGraph>>().add(graph));
    let tree = ClipTree {
        appearance: 1,
        gender: 1,
    };
    let rest = ClipRest(default(), Vec3::ONE, default());
    let mut rows = PlayingRows::default();
    rows.trees_mut().add("combat_humanoid");
    let mut performer = Performer::new(pause, default());
    performer.clips.follow(rows.trees(), |_, _| None);
    let berserk = AbilityRow::read(&data, 700).unwrap();
    let (cast, _) = SystemState::<RowAssets>::new(ecs)
        .get_mut(ecs)
        .unwrap()
        .load_row(&install, &graph, &rest, tree, &mut performer, berserk.cast_anim)
        .unwrap();
    let mut snapshot = Performer::new(pause, default());
    snapshot.clips.clone_from(&performer.clips);
    let drawing = crate::scripting::objects::spawn_drawing(
        ecs,
        caster,
        (
            performer,
            rows,
            AnimationPlayer::default(),
            ClipSet::new(),
            graph,
            rest,
            tree,
        ),
    );

    world.complete(&data, caster, CLEARED);
    assert_eq!(world.playing(caster), Some(paragon_core::animation::playing::PAUSE));
    state.ability = 700;
    state.command = start_use(&mut world, caster, target, state.ability);
    state.row = berserk;
    state.phase = CastPhase::Stance;
    hosted_on(&mut world, &install, Some(&mut snapshot), |f, host| {
        host.body.tree = Some(tree);
        host.body.drawing = Some(drawing);
        assert_eq!(state.cast_run(&mut f.game, host, caster, 0, &mut 0), Answer::GoingOn);
    });

    world.ecs_mut().run_system_once(show_played).unwrap();
    assert_eq!(world.ecs().get::<ClipSet>(drawing).unwrap().main(), Some(cast));
    assert!(
        world
            .ecs()
            .get::<AnimationPlayer>(drawing)
            .unwrap()
            .is_playing_animation(cast)
    );
}

/// A zero-time mark still has to cross the playhead and reach the next client hand-out.
/// Clearing the command after the crossing resets the cast record before the queued mark is read.
#[test]
fn berserk_zero_mark_waits_for_hand_out_and_an_interruption_cancels_it() {
    use paragon_core::game::combat::ability::{ABILITY_CAST_IMPACT, AbilityRow};

    const BERSERK: i32 = 700;
    let Some(install) = install() else { return };
    let data = crate::scripting::install_data::InstallData::new(&install, None);
    let row = AbilityRow::read(&data, BERSERK).unwrap();
    assert_eq!(row.cast_anim, 144);
    let mut trees = paragon_core::animation::trees::TreeSet::default();
    trees.add("combat_humanoid");
    let file = tree_file(&install, &trees, row.cast_anim).unwrap();
    let seconds = paragon_data::animation_clips::read_clip(&install, &file)
        .unwrap()
        .length;
    let track = clip_events(&install, &file).unwrap();
    let first = track.iter().find(|m| m.id == 7).unwrap();
    assert_eq!(first.time, 0.0);
    for interrupted in [false, true] {
        let mut world = World::default();
        let (caster, target, mut state) = casting_for(&mut world, BERSERK);
        state.row = row;
        // Start at the cast clip with CAST_START's result already in the record.
        state.phase = CastPhase::Stance;
        let record = &mut world.creature_mut(caster).unwrap().cast;
        record.ability = BERSERK;
        record.target = target;
        let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
        performer.clips.follow(&trees, |_, _| None);
        performer
            .clips
            .insert(row.cast_anim, (AnimationNodeIndex::new(1), seconds));
        world.insert_part(caster, PlayingRows::default());
        hosted_on(&mut world, &install, Some(&mut performer), |f, host| {
            host.body.tree = Some(crate::world::level::ClipTree {
                appearance: 1,
                gender: 1,
            });
            let mut duration = 0;
            let answer = state.cast_run(&mut f.game, host, caster, 0, &mut duration);
            assert_eq!(answer, Answer::GoingOn);
            assert_eq!(f.game.world.playing(caster), Some(row.cast_anim));
            assert!(due(f.game.world).is_empty(), "no impact at cast setup");
            raise_mark(&mut f.game, caster, &file, first);
            assert!(due(f.game.world).is_empty(), "no impact before hand-out");
            if interrupted {
                f.game.world.complete(f.game.tables, caster, CLEARED);
                assert_eq!(f.game.world.creature(caster).unwrap().cast.ability, 0);
            }
            hand_out_clip_events(&mut f.game, &mut CastBody);
            assert_eq!(f.game.world.ecs().resource::<ClipEvents>().waiting(), 0);
            let hits: Vec<_> = due(f.game.world)
                .into_iter()
                .filter(|(kind, _)| *kind == ABILITY_CAST_IMPACT)
                .map(|(_, ints)| (ints[0], ints[2]))
                .collect();
            if interrupted {
                assert!(hits.is_empty());
            } else {
                assert_eq!(hits, [(BERSERK, 1)]);
            }
        });
    }
}

#[test]
fn a_use_nothing_clears_ends_in_success_at_its_next_step() {
    let Some(install) = install() else { return };
    let mut world = World::default();
    let (caster, _, state) = casting(&mut world);
    let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
    assert!(due(&mut world).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
    // Its runner again in the same step (no head between): it still waits, ended by nothing.
    let state = frame(&mut world, &install, caster, state).expect("still waiting");
    assert!(world.finished(caster));
    assert!(due(&mut world).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
    // The next step's head ends it (`end_finished_command`, at its turn in the world pass), then the runner lets it
    // go.
    keep_event_ints(&mut world, caster);
    world.advance_step(&paragon_core::game::NoTables);
    assert!(world.orders(caster).unwrap().current.is_none());
    assert!(frame(&mut world, &install, caster, state).is_none());
    // Its COMMAND_COMPLETE ran inside the end (`RunEventScript` at 0x00743EFA), and none waits on the queue.
    assert_eq!(kept_event_ints(&world, caster), (Some(USE_ABILITY), Some(SUCCESSFUL)));
    assert!(due(&mut world).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
}

#[test]
fn own_cast_event7_preserves_per_hit_not_left() {
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    let Some(game) = crate::test_support::game() else {
        return;
    };
    // A private index so the virtual event track never affects other tests.
    let install = paragon_assets::Index::build_for_campaign(&game, None, None, "Single Player").unwrap();
    let tree = crate::world::level::ClipTree {
        appearance: 12,
        gender: 1,
    };
    let trees = crate::creature::trees::appearance_set(&install, tree.appearance, tree.gender);
    // Use a row outside CASTS so the command reads the creature's own clip.
    let row = 1;
    let file = crate::scripting::performer::clips::tree_clip(&install, &trees, row).unwrap();
    let stem = file.strip_suffix(".ani").unwrap_or(&file);
    // With no time field all marks fall due at clip start, in file order.
    let run = |marks: &[(u32, &str)]| {
        let mut track = Writer::new("EVT", "V1.0");
        let mark = track.add_template(
            "EVNT",
            &[
                FieldSpec::scalar(4017, Type::U32),
                FieldSpec::scalar(4019, Type::String),
            ],
        );
        let root = track.root("EVT", &[FieldSpec::of_struct(4020, mark, LIST)]);
        for (event, &(kind, text)) in track.structs(root, 4020, marks.len()).into_iter().zip(marks) {
            track.u32(event, 4017, kind);
            track.string(event, 4019, text);
        }
        install.add_virtual_file("test", &format!("{stem}.evt"), track.save());
        let mut world = World::default();
        let (caster, target, mut state) = casting(&mut world);
        state.phase = CastPhase::Stance;
        state.row.cast_anim = row;
        let record = &mut world.creature_mut(caster).unwrap().cast;
        record.ability = state.ability;
        record.target = target;
        let timing = own_cast_timing(&install, None, &world, caster, row, Some(tree), None).unwrap();
        assert_eq!(timing.impacts.len(), marks.iter().filter(|m| m.0 == 7).count());
        hosted(&mut world, &install, |f, host| {
            host.body.tree = Some(tree);
            state.cast_run(&mut f.game, host, caster, 0, &mut 0);
            let track = clip_events(&install, &file).unwrap();
            assert!(due(f.game.world).is_empty(), "cast setup did not raise a timed hit");
            for mark in track.iter().filter(|m| matches!(m.id, 7 | 9 | 10)) {
                hand_out_mark(&mut f.game, caster, &file, mark);
            }
        });
        let hits: Vec<_> = due(&mut world)
            .into_iter()
            .filter(|(kind, _)| *kind == paragon_core::game::combat::ability::ABILITY_CAST_IMPACT)
            .map(|(_, ints)| (ints[2], ints.get(3).copied()))
            .collect();
        hits
    };
    assert_eq!(run(&[(7, "Left"), (7, "|PlayHit")]), [(1, Some(0)), (2, Some(1))]);
    assert_eq!(
        run(&[(7, ""), (7, "LeftHand"), (7, "|Left")]),
        [(1, None), (2, Some(0)), (3, Some(1))]
    );
    // A cast without a projectile raises its event 7 with its text, and one more at its load, which has none
    // (`OnAnimationEvent` 0x006C0BF0; `OnAnimEventProjectileLoad` 0x006B6F60, CCCreature.cpp:9618-9619).
    assert_eq!(run(&[(7, "Left"), (9, "load")]), [(1, Some(0)), (2, None)]);
}

/// When a body with no clips is asked to draw over its legs (SetWeaponState with its overlay set) while its weapons
/// are sheathed, its drawn bytes shall stay as they are: with no overlay clip the handler only changes the combat
/// trees, which the weapons' own clips' events then follow. [CSSubActionHandler::SetWeaponState 0x007A4F90
/// (`HasAnimation` at 0x007A5002, `SetCombatTrees` at 0x007A502E-0x007A5036)]
#[test]
fn an_overlay_draw_with_no_clip_leaves_the_weapons_sheathed() {
    use paragon_core::game::carrier::CarrierHost;
    let index =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-overlay-draw"), None, None).unwrap();
    let mut world = World::default();
    let caster = world.add(ObjectType::Creature, "caster", "", world.module(), CoreVec3::ZERO);
    assert!(!world.creature(caster).unwrap().combat.weapons_drawn());
    hosted(&mut world, &index, |f, host| {
        host.overlay_stance(f.game.world, caster, true);
    });
    assert!(
        !world.creature(caster).unwrap().combat.weapons_drawn(),
        "the weapons still sheathed"
    );
}
