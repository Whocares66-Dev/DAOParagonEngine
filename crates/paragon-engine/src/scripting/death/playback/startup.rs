//! A death's first tick: the creature's movement stopped, core's sub-action 51 played, the clip's controller-off event
//! timed.

use super::super::{ControllerOffAt, DeathBodies, controller::CONTROLLER_OFF_EVENT};
use super::Dying;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{clip_event_ms, row_file};
use bevy::prelude::*;
use paragon_core::game::effects::death::{self, DeathPlay};
use paragon_core::world::state::timer::WorldClock;

/// The first tick of a creature's death sub-action (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, its death case),
/// core's [`death::death_step`], which picks the row, plays it through the creature's one play and times the death, from
/// the body's current row. Before it the creature's movement controller is hard-stopped: the death notice does
/// (`SEffectsHolder_OnDeath` 0x006B3620 calls `MovementController::HardStop` 0x00A63AF0, state 0 at once), so a death
/// in a start clip does not become a stop clip over the corpse. After it the row's clip event 0x23 (35) is timed, which
/// turns the controller off when the clip reaches it (`OnAnimationEvent` 0x006C0BF0); a step that plays nothing (the
/// effect's flag 0) has none.
pub(super) fn start_death(
    access: &mut ParamSet<(&World, DeathBodies)>,
    commands: &mut Commands,
    entity: Entity,
    object: u32,
) {
    let current = {
        let DeathBodies {
            mut creatures, rows, ..
        } = access.p1();
        let Ok((_, _, mut walker, _)) = creatures.get_mut(entity) else {
            return;
        };
        crate::scripting::performer::stops::hard_stop(commands, entity, &mut walker);
        match rows.of(entity) {
            Some(recorded) => recorded.current(),
            None => return,
        }
    };
    commands.entity(entity).insert(Dying);
    commands.queue(move |world: &mut World| {
        let step = crate::scripting::rules::with_tables(world, |game| {
            death::death_step(game.world, game.tables, object, current)
        });
        let Some((row, _)) = step.filter(|&(_, play)| play != DeathPlay::Held) else {
            return;
        };
        let install = crate::world::level::Install::of(world);
        let (Some(install), Some(performer), Some(tree), Some(clock)) = (
            install,
            world.get::<Performer>(entity),
            world.get::<crate::world::level::ClipTree>(entity),
            world.get_resource::<WorldClock>(),
        ) else {
            return;
        };
        let off = row_file(&install, *tree, performer, row)
            .and_then(|(file, _)| clip_event_ms(&install, &file, CONTROLLER_OFF_EVENT))
            .map(|ms| ControllerOffAt(clock.now as f32 + paragon_core::ai::movement::ms_seconds(ms)));
        if let Some(off) = off {
            world.entity_mut(entity).insert(off);
        }
        debug!("object {object} dies: animation {row}");
    });
}

#[cfg(test)]
mod tests {
    use paragon_core::game::performing::{DEAD, DIE};
    use paragon_core::game::sync;
    use paragon_core::world::game::Data;
    use paragon_core::world::state::object::ObjectType;

    /// The death effect (type 7) and its script int 0, a positive row for the engine's IsSync test.
    const DEATH_EFFECT: i32 = 7;
    const DEATH_ROW: usize = 0;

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
    fn a_sync_death_binds_the_creator_and_victim() {
        let mut world = paragon_core::world::World::default();
        let creator = world.add(ObjectType::Creature, "creator", "", 0, paragon_core::math::Vec3::ZERO);
        let victim = world.add(ObjectType::Creature, "victim", "", 0, paragon_core::math::Vec3::ZERO);
        world.model_state_mut(victim).unwrap().appearance = paragon_core::game::combat::deathblow::DWARF_APPEARANCE;
        let mut effect = paragon_core::game::effects::EffectData {
            kind: DEATH_EFFECT,
            creator,
            ..Default::default()
        };
        effect.script.set_int(DEATH_ROW, 1);
        effect.script.set_object(1, victim);
        for object in [creator, victim] {
            *world.effects_mut(object).unwrap() = vec![effect.clone()].into();
            sync::sync_death_shown(&mut world, &DeathTables, object);
            assert_eq!(
                world.sync_align(object).unwrap().bound,
                Some(if object == creator { victim } else { creator })
            );
        }
    }
}

#[cfg(test)]
#[test]
fn deathblow_merge_counts_off_chain_row() {
    use crate::creature::clipset::{ClipSet, PAUSE_ROW};
    use crate::scripting::install_data::InstallData;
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
    use paragon_core::world::state::object::ObjectType;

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
        // The frame's 16 ms (`update_creatures` advances the clock at its head) brings the world to `now`.
        game.world.clock_mut().now = now - 0.016;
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
    let due = w.pending_death(victim).unwrap().due.unwrap();
    let events = [2.30, 6.14, 6.30].map(|elapsed| tick(&mut app, now + elapsed));
    assert!(
        (due - now - 6.133).abs() < 0.001,
        "deadline {due}, start {now}, events {events:?}"
    );
    assert_eq!(events, [0, 1, 0]);
}
