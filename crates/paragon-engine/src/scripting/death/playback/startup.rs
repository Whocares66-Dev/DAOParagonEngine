//! Starting a death clip and recording its step length.

use super::super::{ControllerOffAt, DeathBodies, controller::CONTROLLER_OFF_EVENT};
use super::Dying;
use crate::creature::clipset::Next;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{
    BLEND, Performer, TRANSITION_BLEND,
    clips::{load_row, row_file},
    effects::clip_event_times,
};
use bevy::prelude::*;
use paragon_core::animation::sync_align::SyncAlign;
use paragon_core::animation::{StateRows, StepRows, animation_step_length, body_animation_loops};
use paragon_core::game::effects::animation::object_animation_loops;
use paragon_core::game::effects::death::{self, DeathPlay};
use paragon_core::game::performing::{DEAD, DIE, row_transition};
use paragon_core::game::sync;
use paragon_core::world::game::Data;
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::timer::WorldClock;

pub(super) fn start_death(
    access: &mut ParamSet<(&World, DeathBodies)>,
    install: &paragon_assets::Index,
    data: &InstallData,
    commands: &mut Commands,
    clock: &WorldClock,
    entity: Entity,
    object: u32,
) {
    let now = clock.now as f32;
    // A death in a start clip must not become a stop clip over the corpse: the creature's death notice
    // hard-stops its movement controller (`SEffectsHolder_OnDeath` 0x006B3620 calls
    // `MovementController::HardStop` 0x00A63AF0, state 0 at once).
    let current = {
        let DeathBodies {
            mut creatures, rows, ..
        } = access.p1();
        let Ok((_, _, _, _, _, mut walker, ..)) = creatures.get_mut(entity) else {
            return;
        };
        crate::scripting::performer::stops::hard_stop(commands, entity, &mut walker);
        match rows.of(entity) {
            Some(recorded) => recorded.current(),
            None => return,
        }
    };
    // Sub-action 51's first tick (`paragon_core::game::effects::death::death_step`): the death's row
    // through SkipToStateLoop from the creature's current row, and how it plays; a creature dead with no
    // death effect (its health set to 0 alone) plays Die.
    let world = paragon_core::world::World::from_ecs(access.p0());
    let resumed = death::resumes_death_step(world, object);
    let (row, play) = death_step(world, data, object, current).unwrap_or((DIE, DeathPlay::Once));
    let holder = world.entity_of(object);
    let killer = death::killer_rows(world, object);
    let sync = play == DeathPlay::Sync;
    let placement = sync.then(|| death::death_placement(world, data, object)).flatten();
    if sync
        && let Some(holder) = holder
        && let Some(update) = sync_death_record(world, data, object)
    {
        if let Ok(mut alignment) = access.p1().alignment.get_mut(holder) {
            update.apply(&mut alignment);
        } else {
            // The first bind creates the component. Apply any later bind to the same record.
            commands
                .entity(holder)
                .entry::<SyncAlign>()
                .or_insert_with(move || SyncAlign::new(object))
                .and_modify(move |mut alignment| update.apply(&mut alignment));
        }
    }
    if play == DeathPlay::Held
        && let Some(holder) = holder
        && let Ok(mut effects) = access.p1().effects.get_mut(holder)
        && let Some(effect) = effects.valid_mut().find(|effect| effect.kind == DEATH_EFFECT)
    {
        effect.engine.set_flag(DEATH_HELD_FLAG, 0);
    }
    // The death's step time the rules are given (`play_death`), once the body's plays are made.
    let told = {
        let DeathBodies {
            mut graphs,
            mut clip_assets,
            mut creatures,
            mut rows,
            ..
        } = access.p1();
        let Ok((_, _, mut performer, mut player, mut transitions, walker, _, place, figure)) =
            creatures.get_mut(entity)
        else {
            return;
        };
        let Some(mut recorded) = rows.of_mut(entity) else {
            return;
        };
        let pause = performer.pause;
        // Whether a row loops is the body's (`CCObject::IsAnimationLooping` 0x00695390: its trees before
        // the table), as `AnimationStepLength` (0x006957A0) and Done (0x00696C50) ask it.
        let mut clip_of = |performer: &mut Performer, row: i32| match figure {
            Some((graph, rest, tree)) => load_row(
                install,
                &mut graphs,
                &mut clip_assets,
                graph,
                rest,
                *tree,
                performer,
                row,
            ),
            None => performer.clips.get(&row).copied(),
        };
        let (shown, clip) = match clip_of(&mut performer, row) {
            Some(c) => (row, Some(c)),
            None => (DIE, clip_of(&mut performer, DIE)),
        };
        // The death's time: AnimationStepLength of the row (0x006957A0, the sub-action's timer at
        // 0x007AB1D4), its chain of lengths to the first loop, or a clip with the event 0x1F or 0x20 (a
        // sync death's) its length with the killer's row's added.
        let (step_ms, controller_off_ms) = {
            let file = figure.and_then(|(_, _, tree)| row_file(install, *tree, &performer, shown));
            let row_event_ms = clip_event_times(install, || file.as_ref().map(|(file, _)| file.clone()));
            // StepRows asks for lengths through Fn, but resolving a new clip populates the graph.
            // Let the timing rule request exactly the rows it needs, including off-chain merges.
            let resolve = std::cell::RefCell::new(|r| clip_of(&mut performer, r));
            let length_ms = |r| {
                let node = if r == shown { clip } else { resolve.borrow_mut()(r) };
                paragon_core::animation::animation_time_ms(node.map(|(_, seconds)| seconds))
            };
            let step_ms = animation_step_length(
                &StepRows {
                    length_ms: &length_ms,
                    has_node: &|r| r == shown && clip.is_some(),
                    loops: &|r| body_animation_loops(data, Some(recorded.trees()), r),
                    transition_to: &|r| row_transition(data, r),
                    event_ms: &|r, id| (r == shown).then(|| row_event_ms(id as u32)).flatten(),
                    killer,
                },
                shown,
            );
            let controller_off_ms = (play != DeathPlay::Held && clip.is_some())
                .then(|| row_event_ms(CONTROLLER_OFF_EVENT))
                .flatten();
            (step_ms, controller_off_ms)
        };
        let step_seconds = std::time::Duration::from_millis(u64::try_from(step_ms).unwrap_or(0)).as_secs_f32();
        // The blend codes -2.0 and -3.0 fade over a share of the step (`Animation::BlendLength`
        // 0x00694FE0).
        let code = |blend: f32| {
            let ms = paragon_core::game::performing::blend_length(step_ms, blend);
            std::time::Duration::from_millis(u64::try_from(ms).unwrap_or(0))
        };
        // `PlayClipTimed` 0x007A4D50 blends a placed clip at -1.0 below the share 0.01 (0x007A4D83).
        let blend = match play {
            DeathPlay::Loop => code(paragon_core::game::performing::BLEND_CODE_FIFTH),
            DeathPlay::OnceShort => code(paragon_core::game::performing::BLEND_CODE_TWENTIETH),
            DeathPlay::Sync => match placement {
                Some(p) if !sync::placed_clip_fades(&p) => std::time::Duration::ZERO, // 0x007A4D83
                _ => TRANSITION_BLEND,
            },
            DeathPlay::Once | DeathPlay::Held => BLEND,
        };
        let told = if play == DeathPlay::Held {
            // The effect's flag 0 set: no row played, only the step's time.
            step_seconds
        } else if play == DeathPlay::Loop
            && let Some((node, _)) = clip
        {
            // Already in the row's state: its loop, and the step's time 0, so DEATH at once.
            transitions
                .play(&mut recorded, &mut player, shown, node, blend)
                .repeat();
            0.0
        } else if let Some((node, _)) = clip {
            transitions.play(&mut recorded, &mut player, shown, node, blend);
            // The death's clip on to its TransitionTo and the first loop, the dead loop (3) where there is
            // none. Done's own (`CCObject::OnAnimEventAnimationDone` 0x00696C50): the state it tests is the
            // clip's tree node's (`AnimBase::GetAnimationState` 0x00A5E8A0: 1 additive, 2 override), not
            // the table's State column, so a death clip of the normal tree is not faded out; being the
            // playing animation it plays the next one (`Play(GetNextAnimation(), 1.0, 3.0, 0)` at its end:
            // +0x140, the row's TransitionTo, which `SetCurrentAnimation` 0x00A5FCC0 files through
            // `SetNextAnimationIfNotLooping` 0x00A5F480) at the blend 3.0, 1/3 s. The ExecuteEffect
            // sub-action's dead loop is a separate rule, for a creature whose current animation is a loop
            // of a State other than 1 (0x007AB368) or is not 3 while the creature is not visible
            // (0x007AB398), as (3, 1.0, -2.0, loop). Not exact: a death row with no TransitionTo leaves
            // +0x140 as it was in the exe (Done plays the animation before the death, then the sub-action's
            // tick plays Dead at -2.0), where this hands on to Dead at 3.0.
            let ended_in_loop = transitions.follow(
                shown,
                pause,
                |r| paragon_core::game::performing::death_transition(data, r),
                |r| body_animation_loops(data, Some(recorded.trees()), r),
                |r| clip_of(&mut performer, r).map(|c| c.0),
            );
            if !ended_in_loop && let Some((dead, _)) = clip_of(&mut performer, DEAD) {
                transitions.and_then(Next::looping(dead, DEAD));
            }
            info!(
                "{now:.2} s: object {object} dies: animation {shown}{} ({step_seconds:.2} s)",
                if sync { ", a sync death" } else { "" }
            );
            step_seconds
        } else {
            // No clip of the row and none of Die: `AnimationStepLength` (0x006957A0) is 0 for a creature
            // with no animation base and sums no node lengths where there is no node, so the step's timer
            // (`+0xC + length`, 0x007AB24A) is already out and DEATH is raised on the next tick
            // (0x007AB417), not after paragon-core's DEATH_DELAY.
            if let Some((dead, _)) = clip_of(&mut performer, DEAD) {
                transitions.play(&mut recorded, &mut player, DEAD, dead, BLEND).repeat();
            }
            step_seconds
        };
        // A death clip with a gob track moves the dying creature (the deathblow's `sw_dblow_die_v1`), by
        // its root motion through the controller (#402): lerped to the placement of a sync death
        // (`ApplyAnimationPlacement` 0x007A3370), with none for the others, which `Play` (slot 0xB0,
        // 0x007AB1E5) plays unplaced.
        if play != DeathPlay::Held
            && let (Some((_, _, tree)), Some((_, length))) = (figure, clip)
        {
            commands.queue(crate::scripting::performer::effects::start_motion(
                entity,
                install,
                tree,
                &performer,
                shown,
                length,
                place.translation,
                walker.orientation,
                placement,
            ));
        }
        // The clip's event 0x23 (35) turns the controller off when the clip reaches it (`OnAnimationEvent`
        // 0x006C0BF0).
        if let Some(ms) = controller_off_ms {
            commands
                .entity(entity)
                .insert(ControllerOffAt(now + paragon_core::ai::movement::ms_seconds(ms)));
        }
        commands.entity(entity).insert(Dying);
        told
    };
    if !resumed
        && let Some(mut deaths) = access.p1().deaths
        && let Some(death) = deaths.dying.iter_mut().find(|death| death.creature == object)
        && death.due.is_some()
    {
        death.due = Some(clock.now + f64::from(told));
    }
}

/// Type 7's engine flag 0 is consumed by the first tick that holds its animation.
const DEATH_EFFECT: i32 = 7;
const DEATH_HELD_FLAG: usize = 0;
/// The death effect's script integer 0 is a positive row for the engine's IsSync test.
const DEATH_ROW: usize = 0;
const SHORT_BLEND_APPEARANCE: i32 = 0x4E29;

struct SyncDeathRecord {
    bound: Option<u32>,
    dwarf_offset: Option<(bool, Option<f32>)>,
}

impl SyncDeathRecord {
    fn apply(self, alignment: &mut SyncAlign) {
        if let Some(partner) = self.bound {
            alignment.bound = Some(partner);
        }
        if let Some((is_dwarf, offset)) = self.dwarf_offset {
            if let Some(record) = alignment.record_mut_if_made() {
                record.dwarf_offset = 1.0;
            }
            alignment.set_dwarf_offset_from_table(is_dwarf, offset);
        }
    }
}

/// The binding and dwarf offset that core's sync_death_shown writes before the placed clip starts.
fn sync_death_record(world: &paragon_core::world::World, data: &dyn Data, object: u32) -> Option<SyncDeathRecord> {
    use paragon_core::game::combat::deathblow::{COLUMN_DWARF_OFFSET, DWARF_APPEARANCE};
    let effect = world
        .effects(object)?
        .valid()
        .find(|effect| effect.kind == DEATH_EFFECT)?;
    let partner = paragon_core::game::effects::sync_pair::partner(object, effect);
    let bound = (effect.script.ints().get(DEATH_ROW).copied().unwrap_or(0) > 0).then_some(partner);
    let dwarf_offset = (effect.creator == object && !sync::dont_interpolate(effect)).then(|| {
        let is_dwarf = world.get(partner).is_some_and(|o| o.kind == ObjectType::Creature)
            && world
                .model_state(partner)
                .is_some_and(|model| model.appearance == DWARF_APPEARANCE);
        let offset = data.m2da_float(sync::TABLE_SYNC_ABILITIES, COLUMN_DWARF_OFFSET, effect.ability, "");
        (is_dwarf, offset)
    });
    (bound.is_some() || dwarf_offset.is_some()).then_some(SyncDeathRecord { bound, dwarf_offset })
}

/// Read the first tick of ExecuteEffect. The system clears the held flag through its Effects query.
fn death_step(
    world: &paragon_core::world::World,
    data: &dyn Data,
    object: u32,
    current: i32,
) -> Option<(i32, DeathPlay)> {
    let effect = world
        .effects(object)?
        .valid()
        .find(|effect| effect.kind == DEATH_EFFECT)?;
    let (animation, sync) = death::death_shown(world, object)?;
    let held = effect.engine.is_flag_set(DEATH_HELD_FLAG);
    let loops = |row| object_animation_loops(world, data, object, row);
    let state = |row| paragon_core::animation::rows::get_anim_state(data, row);
    let flags = paragon_core::game::effects::queries::effects_flags(world, data, object);
    // IsSync for a death effect uses script int 0. The placement branch uses death_shown's sync flag.
    let row = if effect.script.ints().get(DEATH_ROW).copied().unwrap_or(0) <= 0
        && flags & 5 != 0
        && state(current) == paragon_core::animation::rows::STATE_LYING
    {
        DEAD
    } else if held {
        animation
    } else {
        let rows = StateRows {
            state: &state,
            loops: &loops,
            transition_to: &|row| row_transition(data, row),
        };
        paragon_core::animation::skip_to_state_loop(&rows, current, animation)
    };
    let play = if loops(row) {
        DeathPlay::Loop
    } else if held {
        DeathPlay::Held
    } else if sync {
        DeathPlay::Sync
    } else if world.model_state(object)?.appearance == SHORT_BLEND_APPEARANCE {
        DeathPlay::OnceShort
    } else {
        DeathPlay::Once
    };
    Some((row, play))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::clipset::PAUSE_ROW;

    struct DeathTables;

    impl Data for DeathTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != paragon_core::tables::anim_base::ID {
                return None;
            }
            match (column, row) {
                ("Type", DEAD) | ("State", DEAD | DIE) => Some(1),
                ("TransitionTo", DIE) => Some(DEAD),
                _ => None,
            }
        }

        fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
            (table == paragon_core::tables::anim_base::ID && column == "AnimName").then(|| "death".into())
        }

        fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            (table == sync::TABLE_SYNC_ABILITIES && column == "DwarfOffset").then_some(1.25)
        }
    }

    #[test]
    fn the_host_death_step_matches_core_for_held_placed_and_looping_deaths() {
        let mut world = paragon_core::world::World::default();
        let object = world.add(ObjectType::Creature, "dying", "", 0, paragon_core::math::Vec3::ZERO);
        for (appearance, death_row, sync, held, flags, current, expected) in [
            (0, 0, 0, 0, 0, PAUSE_ROW, (DIE, DeathPlay::Once)),
            (
                SHORT_BLEND_APPEARANCE,
                0,
                0,
                0,
                0,
                PAUSE_ROW,
                (DIE, DeathPlay::OnceShort),
            ),
            (0, 0, 1, 0, 0, PAUSE_ROW, (DIE, DeathPlay::Sync)),
            (0, 0, 1, 2, 0, PAUSE_ROW, (DIE, DeathPlay::Held)),
            (0, 0, 0, 1, 4, DIE, (DEAD, DeathPlay::Loop)),
            (0, 1, 0, 1, 4, DIE, (DIE, DeathPlay::Held)),
        ] {
            let mut effect = paragon_core::game::effects::EffectData {
                kind: DEATH_EFFECT,
                animation: DIE,
                flags,
                ..default()
            };
            effect.script.set_int(DEATH_ROW, death_row);
            effect.script.set_int(1, sync);
            effect.engine.set_flag(DEATH_HELD_FLAG, held);
            *world.effects_mut(object).unwrap() = vec![effect].into();
            world.model_state_mut(object).unwrap().appearance = appearance;
            assert_eq!(death_step(&world, &DeathTables, object, current), Some(expected));
            assert_eq!(
                death::death_step(&mut world, &DeathTables, object, current),
                Some(expected)
            );
        }
    }

    #[test]
    fn the_host_sync_death_record_matches_core_for_the_creator_and_victim() {
        let mut world = paragon_core::world::World::default();
        let creator = world.add(ObjectType::Creature, "creator", "", 0, paragon_core::math::Vec3::ZERO);
        let victim = world.add(ObjectType::Creature, "victim", "", 0, paragon_core::math::Vec3::ZERO);
        world.model_state_mut(victim).unwrap().appearance = paragon_core::game::combat::deathblow::DWARF_APPEARANCE;
        let mut effect = paragon_core::game::effects::EffectData {
            kind: DEATH_EFFECT,
            creator,
            ..default()
        };
        effect.script.set_int(DEATH_ROW, 1);
        effect.script.set_object(1, victim);
        for object in [creator, victim] {
            *world.effects_mut(object).unwrap() = vec![effect.clone()].into();
            let mut alignment = SyncAlign::new(object);
            sync_death_record(&world, &DeathTables, object)
                .unwrap()
                .apply(&mut alignment);
            sync::sync_death_shown(&mut world, &DeathTables, object);
            assert_eq!(world.sync_align(object), Some(&alignment));
        }
    }
}

#[cfg(test)]
#[test]
fn deathblow_merge_counts_off_chain_row() {
    use crate::creature::clipset::{ClipSet, PAUSE_ROW};
    use crate::scripting::{
        objects::spawn_drawing,
        rules::{rules, rules_mut},
    };
    use crate::world::level::{ClipRest, ClipTree, Install, Walker};
    use paragon_core::animation::playing::PlayingRows;
    use paragon_core::frame::{OpenHost, update_creatures, update_out_of_turn};
    use paragon_core::game::{
        Game,
        combat::{
            combat_data::WeaponSet,
            deathblow::{DeathblowHost, deathblow_start},
        },
    };

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let data = InstallData::new(&install, None);
    let mut world = paragon_core::world::World::default();
    let area = world.add(ObjectType::Area, "area", "", world.module(), default());
    let attacker = world.hero();
    world.put_in_area(attacker, area);
    world.model_state_mut(attacker).unwrap().appearance = 1;
    world
        .creature_mut(attacker)
        .unwrap()
        .combat
        .set_weapon_set(WeaponSet::OneWeapon);
    let victim = world.add(ObjectType::Creature, "broodmother", "", area, default());
    let mut rows = PlayingRows::default();
    rows.trees_mut().apply(0, "c_broodmoma_cbt", None);
    rows.play(PAUSE_ROW, Some(&data));
    let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
    performer.clips.follow(rows.trees(), |_, _| None);
    let mut app = App::new();
    world.move_into(app.world_mut());
    app.insert_resource(Install(install.clone()))
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_systems(Update, super::die);
    let graph = app
        .world_mut()
        .resource_mut::<Assets<AnimationGraph>>()
        .add(AnimationGraph::new());
    spawn_drawing(
        app.world_mut(),
        victim,
        (
            performer,
            rows,
            AnimationPlayer::default(),
            ClipSet::new(),
            Walker::default(),
            Transform::IDENTITY,
            AnimationGraphHandle(graph),
            ClipRest(default(), Vec3::ONE, default()),
            ClipTree {
                appearance: 0,
                gender: 3,
            },
        ),
    );
    let tick = |app: &mut App, now| {
        let mut game = Game::bare(rules_mut(app.world_mut()));
        game.tables = &data;
        game.world.clock_mut().now = now;
        update_out_of_turn(game.world, victim);
        update_creatures(&mut game, 16.0, false, &OpenHost, &mut |_, _| {});
        game.world.mod_core_events_mut().take_creature_died().len()
    };
    let mut game = Game::bare(rules_mut(app.world_mut()));
    game.tables = &data;
    assert_eq!(game.world.playing(victim), Some(PAUSE_ROW));
    let started = deathblow_start(
        &mut game,
        attacker,
        victim,
        19,
        DeathblowHost {
            gore: true,
            standin: None,
            attacker_look: None,
            target_look: None,
            target_playing: Some(PAUSE_ROW),
            rand: &mut || 0,
        },
    );
    assert_eq!(
        death::death_shown(game.world, victim),
        Some((351, false)),
        "{started:?}"
    );
    assert_eq!(death::killer_rows(game.world, victim).unwrap().1, 364);
    let now = game.world.clock().now;
    assert_eq!(tick(&mut app, now), 0);
    app.update();
    let w = rules(app.world());
    assert_eq!(w.playing(victim), Some(351));
    let due = w.deaths().dying[0].due.unwrap();
    let events = [2.30, 6.14, 6.30].map(|elapsed| tick(&mut app, now + elapsed));
    assert!(
        (due - now - 6.133).abs() < 0.001,
        "deadline {due}, start {now}, events {events:?}"
    );
    assert_eq!(events, [0, 1, 0]);
}
