use crate::creature::clipset::ClipSet;
use crate::scripting::performer::{Performer, Stance};
use crate::world::level::creature_spawn::ClipTree;
use crate::world::level::redraw::{paused_body, restore_stance};
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::animation::{playing::PlayingRows, trees::TreeSet};
use std::sync::Arc;

pub(super) fn attach(
    install: &Arc<Index>,
    commands: &mut Commands,
    walker: Entity,
    performer: Performer,
    kept_performer: Option<Mut<Performer>>,
    base: TreeSet,
    ctree: ClipTree,
    pause: AnimationNodeIndex,
) -> (bool, Option<Stance>) {
    let transitions = ClipSet::of_install(install);
    // A figure drawn again keeps what the creature is doing; only its figure's clips are new.
    if let Some(mut kept) = kept_performer {
        let shape_changed = kept.refigure(performer, |set, row| {
            crate::scripting::performer::clips::tree_file(install, ctree, set, row)
        });
        let stance = restore_stance(&mut kept);
        let pause = stance.map_or(pause, |to| to.pause);
        commands
            .entity(walker)
            .insert(paused_body(transitions, kept.clips.trees().clone(), pause));
        (shape_changed, stance)
    } else {
        // The body's first rows with the trees its model was built with (`BuildModel` 0x006BDC70).
        let mut rows = PlayingRows::default();
        *rows.trees_mut() = base;
        commands.entity(walker).insert((performer, transitions, rows));
        (false, None)
    }
}

#[test]
fn hero_and_npc_redress_keep_combat_cycles_speeds_and_looping_pause() {
    use crate::world::level::hero::Walker;
    use crate::world::level::redraw::keep_through_redress;
    use bevy::animation::RepeatAnimation;
    use bevy::ecs::system::SystemState;

    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
    let install = Arc::new(Index::build(&empty, None, None).unwrap());
    let node = AnimationNodeIndex::new;
    let combat = Stance {
        pause: node(2),
        walk: Some((node(3), 1.5)),
        run: Some((node(4), 2.5)),
        speed: 3.0,
        clip_speed: 4.0,
        run_speed: 5.0,
        run_clip_speed: 6.0,
    };
    let mut trees = TreeSet::default();
    trees.add("retained");
    let retained = || {
        let mut p = Performer::new(node(0), default());
        p.clips.follow(&trees, |_, _| None);
        p.clips.set_combat_flag(true);
        p
    };
    for has_walk in [true, false] {
        let figure = || {
            let mut p = Performer::new(node(1), default());
            p.walk = has_walk.then_some((node(5), 1.0));
            p.fighting = Some(combat);
            p
        };
        let mut world = World::new();
        let hero = world.spawn((retained(), Walker::default())).id();
        let npc = world.spawn((figure(), Walker::default())).id();
        let mut state = SystemState::<(Commands, Query<(&mut Performer, &mut Walker)>)>::new(&mut world);
        let (mut commands, mut query) = state.get_mut(&mut world).unwrap();
        let (old, mut walker) = query.get_mut(hero).unwrap();
        let (_, stance) = attach(
            &install,
            &mut commands,
            hero,
            figure(),
            Some(old),
            default(),
            ClipTree {
                appearance: 0,
                gender: 0,
            },
            node(1),
        );
        walker.refigure(default(), stance);
        state.apply(&mut world);
        keep_through_redress(&mut world, npc, retained(), default());
        for entity in [hero, npc] {
            let e = world.entity(entity);
            let p = e.get::<Performer>().unwrap();
            assert!(p.in_combat());
            assert_eq!(p.pause, combat.pause);
            assert_eq!(
                (p.walk, p.run),
                if has_walk {
                    (combat.walk, combat.run)
                } else {
                    (None, None)
                }
            );
            let w = e.get::<Walker>().unwrap();
            assert_eq!((w.pause, w.walk, w.run), (Some(node(2)), Some(node(3)), Some(node(4))));
            assert_eq!(
                (w.walk_speed, w.clip_speed, w.run_speed, w.run_clip_speed),
                (3.0, 4.0, 5.0, 6.0)
            );
            assert_eq!(e.get::<PlayingRows>().unwrap().trees(), &trees);
            assert_eq!(
                e.get::<PlayingRows>().unwrap().current(),
                crate::creature::clipset::PAUSE_ROW
            );
            assert_eq!(e.get::<ClipSet>().unwrap().main(), Some(combat.pause));
            let active = e.get::<AnimationPlayer>().unwrap().animation(combat.pause).unwrap();
            assert_eq!(active.repeat_mode(), RepeatAnimation::Forever);
        }
    }
}
