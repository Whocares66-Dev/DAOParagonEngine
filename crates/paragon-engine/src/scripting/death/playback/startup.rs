//! The first frame a drawing shows a death.

use super::{Dying, Walker, rules};
use bevy::prelude::*;
use paragon_core::game::effects::death;

/// A queued death waits for its owner's step. A fresh step already issued the play,
/// even when it completed on the first tick. Only a restored body may need a play.
pub(super) fn start_death(
    access: &mut ParamSet<(&World, Query<&mut Walker>)>,
    commands: &mut Commands,
    entity: Entity,
    object: u32,
    current: i32,
) {
    let world = rules::rules(access.p0());
    let pending = world.pending_death(object).is_some();
    if pending && !death::started_death_step(world, object) {
        return;
    }
    let restore = death::needs_death_pose(world, object);
    let mut walkers = access.p1();
    let Ok(mut walker) = walkers.get_mut(entity) else {
        return;
    };
    crate::scripting::performer::stops::hard_stop(commands, entity, &mut walker);
    commands.entity(entity).insert(Dying);
    if restore {
        commands.queue(move |world: &mut World| {
            rules::with_tables(world, |game| {
                death::death_step(game.world, game.tables, object, current);
            });
        });
    }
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
    use crate::scripting::performer::Performer;
    use crate::scripting::{
        objects::spawn_drawing,
        rules::{rules, rules_mut},
    };
    use crate::world::level::{ClipRest, ClipTree, Install, Walker};
    use paragon_core::animation::playing::PlayingRows;
    use paragon_core::frame::update_out_of_turn;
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
    let mut app = App::new();
    world.move_into(app.world_mut());
    app.insert_resource(Install(install.clone()))
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_systems(Update, super::die.run_if(super::die_needed));
    let draw = |app: &mut App| {
        let mut rows = PlayingRows::default();
        rows.trees_mut().apply(0, "c_broodmoma_cbt", None);
        rows.play(PAUSE_ROW, Some(&data));
        let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
        performer.clips.follow(rows.trees(), |_, _| None);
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
        )
    };
    let drawing = draw(&mut app);
    let redraw = |app: &mut App, drawing: Entity| {
        app.world_mut().entity_mut(drawing).despawn();
        let drawing = draw(app);
        assert_eq!(rules(app.world()).playing(victim), Some(PAUSE_ROW));
        app.update();
        assert_eq!(rules(app.world()).playing(victim), Some(351));
        drawing
    };
    let tick = |app: &mut App, now, expected_ms| {
        let mut game = Game::bare(rules_mut(app.world_mut()));
        game.tables = &data;
        game.world.clock_mut().now = now;
        update_out_of_turn(&mut game, victim);
        // OpenHost leaves the command step to the caller. Give it this turn's ObjectTimer grant.
        let ms = game.world.activity(victim).unwrap().timer.step_ms();
        assert_eq!(ms, expected_ms);
        paragon_core::game::carry_out::step_object_commands(&mut game, victim, ms as f32);
        game.world.mod_core_events_mut().take_creature_died()
    };
    // Stamp the victim's timer on the turn before the hit.
    assert!(tick(&mut app, 10.00075, 0).is_empty());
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
    // A lethal hit can land after the victim's turn. The drawing sees zero health,
    // but only StepCommands (0x0073D320) can start the queued ExecuteEffect.
    game.world.store_property(
        victim,
        paragon_core::game::combat::HEALTH,
        paragon_core::world::properties::PropertyValue::Current,
        0.0,
    );
    assert!(game.world.creature_dead(victim));
    let orders = game.world.orders(victim).unwrap();
    assert!(orders.current.is_none());
    assert_eq!(
        orders.commands.front().unwrap().kind,
        paragon_core::game::commands::EXECUTE_EFFECT
    );
    app.update();
    assert_eq!(
        rules(app.world()).playing(victim),
        Some(PAUSE_ROW),
        "death still queued"
    );
    assert!(app.world().get::<Dying>(drawing).is_none());

    assert!(tick(&mut app, 10.25075, 250).is_empty());
    let world = rules(app.world());
    assert_eq!(world.playing(victim), Some(351));
    let step = world.orders(victim).unwrap().sub_actions.kept_effect().unwrap();
    assert_eq!((step.length_ms, step.elapsed_ms), (6133, 0));
    let plays = world.playing_rows(victim).unwrap().plays();
    app.update();
    assert!(app.world().get::<Dying>(drawing).is_some());
    assert_eq!(rules(app.world()).playing_rows(victim).unwrap().plays(), plays);

    // Replacing the drawing must leave the actor's time intact.
    let drawing = redraw(&mut app, drawing);
    assert!(tick(&mut app, 12.55075, 2300).is_empty());
    let drawing = redraw(&mut app, drawing);

    // The 6133rd whole millisecond precedes 6.133 seconds of floating-point elapsed time.
    assert!(tick(&mut app, 16.38275, 3832).is_empty());
    assert_eq!(
        tick(&mut app, 16.38325, 1),
        [paragon_core::modding::CreatureDiedRecord {
            creature: victim,
            killer: attacker
        }]
    );
    assert!(tick(&mut app, 16.55075, 167).is_empty());

    // A corpse with no command still needs its pose when drawn again.
    let world = rules_mut(app.world_mut());
    world.clear_all_commands(&data, victim);
    assert!(world.pending_death(victim).is_none());
    redraw(&mut app, drawing);
    assert!(tick(&mut app, 16.65075, 100).is_empty());
}
