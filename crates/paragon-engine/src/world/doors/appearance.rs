use super::PlaceableRest;
use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::clips::tree_clip;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::body_animation_loops;
use paragon_core::animation::play::Played;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::world::state::object::Object;
use std::time::Duration;

/// The nodes of this drawing's graph, loaded as the placeable plays each row.
#[derive(Component, Default)]
pub(super) struct Shown {
    plays: u32,
    nodes: HashMap<i32, AnimationNodeIndex>,
}

/// Show the row core played, including the one handed on by Done (0x0074D200).
/// ClipSet raises that event from an actual one-shot, even when no idle follows.
/// Neither a missing transition nor an assignment of the next row is a play.
pub(super) fn placeable_looks(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut clips: ResMut<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    objects: Query<(&Object, &PlayingRows)>,
    mut told: MessageReader<Played>,
    mut latest: Local<HashMap<u32, Played>>,
    mut placeables: Query<
        (
            Entity,
            &Draws,
            &PlaceableRest,
            Option<(
                &mut Shown,
                &mut ClipSet,
                &mut AnimationPlayer,
                &mut AnimationGraphHandle,
            )>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
) {
    latest.clear();
    latest.extend(told.read().map(|&p| (p.object, p)));
    let data = InstallData::new(&install.0, None);
    for (entity, drawn, rest, current) in &mut placeables {
        let Ok((object, rows)) = objects.get(drawn.0) else {
            continue;
        };
        if rows.plays() == 0 || current.as_ref().is_some_and(|(s, ..)| s.plays == rows.plays()) {
            continue;
        }
        let row = rows.current();
        // A model can be drawn several frames after its load. Its current row
        // survives the play message and is shown at full weight on arrival.
        let play = latest.get(&object.id).filter(|p| p.row == row);
        let blend = play
            .filter(|p| p.blend > 0.0)
            .map_or(Duration::ZERO, |p| Duration::from_secs_f32(1.0 / p.blend));
        let looping = body_animation_loops(&data, Some(rows.trees()), row);
        let mut show = |shown: &mut Shown,
                        set: &mut ClipSet,
                        player: &mut AnimationPlayer,
                        graph: &mut AnimationGraphHandle,
                        graphs: &mut Assets<AnimationGraph>| {
            shown.plays = rows.plays();
            let node = if let Some(&node) = shown.nodes.get(&row) {
                node
            } else {
                let Some(file) = tree_clip(&install.0, rows.trees(), row) else {
                    return;
                };
                let Ok(clip) = paragon_data::animation_clips::read_clip(&install.0, &file) else {
                    return;
                };
                let mut made = crate::creature::anim::bevy_clip(&clip, &rest.0);
                // Door idles also name the opening sound at time zero.
                if !looping {
                    crate::audio::creature_sound::add_placeable_events(&install.0, &file, &mut made);
                }
                let Some(mut graph) = graphs.get_mut(&graph.0) else {
                    return;
                };
                let root = graph.root;
                let node = graph.add_clip(clips.add(made), 1.0, root);
                shown.nodes.insert(row, node);
                node
            };
            let active = set.show(player, row, node, blend, play.is_none_or(|p| p.restart));
            active.set_speed(play.map_or(1.0, |p| p.speed));
            if looping {
                active.repeat();
            }
        };
        if let Some((mut shown, mut set, mut player, mut graph)) = current {
            show(&mut shown, &mut set, &mut player, &mut graph, &mut graphs);
        } else {
            let mut shown = Shown::default();
            let mut set = ClipSet::new();
            let mut player = AnimationPlayer::default();
            let mut graph = AnimationGraphHandle(graphs.add(AnimationGraph::new()));
            show(&mut shown, &mut set, &mut player, &mut graph, &mut graphs);
            commands.entity(entity).insert((shown, set, player, graph));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::scripting::machine::{Machine, Op, Script};
    use paragon_core::scripting::value::Value;
    use paragon_core::world::objects::placeable::Placeable;
    use paragon_core::world::objects::placeables::on_model_ready;
    use paragon_core::world::state::object::ObjectType;
    use std::sync::Arc;

    fn opening_door(app: &mut App, install: &paragon_assets::Index) -> (u32, Entity) {
        let rules = paragon_core::world::World::install(app.world_mut());
        let area = rules.add(ObjectType::Area, "hall", "", rules.module(), default());
        let door = rules.add(ObjectType::Placeable, "gate", "", area, default());
        // A door of appearance 7 (StateCnt_Door: row 0 closed, row 2 open), closed.
        rules.model_state_mut(door).unwrap().appearance = 7;
        crate::scripting::install_data::with_install_data(rules, install, |f| {
            on_model_ready(&mut f.game, door, false);
            let open = [
                Op::Const(Value::Int(2)),
                Op::Const(Value::Object(door)),
                Op::Action {
                    command: paragon_core::scripting::commands::names::SET_PLACEABLE_STATE,
                    args: 2,
                },
                Op::Retn,
            ];
            Machine::default()
                .run(&Arc::new(Script::assemble("open", open.into())), f)
                .unwrap();
        });
        let placeable = rules.placeable(door).unwrap();
        assert!(
            placeable.transition_playing(),
            "the transition is under way: {placeable:?}"
        );
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), door, PlaceableRest(default()));
        (door, drawing)
    }

    /// CCPlaceable::AIUpdate (0x0074D8C0) dispatches Done before the world and cursor update.
    /// An opening door becomes usable on that first pass after the crossing (0x0074D200).
    #[test]
    fn a_door_is_usable_on_the_first_world_pass_after_its_clip_ends() {
        use crate::creature::{clip_events::ClipEventsPlugin, clipset::ClipSetPlugin};
        use crate::scripting::world_pass::{ClientProjectiles, FrameSwitched, world_frame};
        use bevy::animation::AnimationPlugin;
        use bevy::time::TimeUpdateStrategy;
        use paragon_core::world::objects::placeable::is_usable_now;

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        let (door, drawing) = opening_door(&mut app, &install);
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            AnimationPlugin,
            ClipSetPlugin,
            ClipEventsPlugin,
        ))
        .insert_resource(crate::world::level::Install(install))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
        .init_resource::<Time<crate::frame::Frame>>()
        .init_resource::<crate::scripting::ScriptCache>()
        .add_message::<crate::audio::creature_sound::ClipSound>()
        .init_schedule(FrameSwitched)
        .init_schedule(ClientProjectiles)
        .init_schedule(crate::scripting::world_pass::CreatureStatue)
        .init_schedule(crate::scripting::world_pass::CreatureTwitch)
        .init_schedule(crate::scripting::world_pass::CreatureStep)
        .add_systems(Update, (world_frame, placeable_looks).chain());

        app.update(); // The first frame starts the clip at zero.
        let node = app.world().get::<ClipSet>(drawing).unwrap().main().unwrap();
        let finished = |app: &App| {
            app.world()
                .get::<AnimationPlayer>(drawing)
                .unwrap()
                .animation(node)
                .unwrap()
                .is_finished()
        };
        for _ in 0..6 {
            app.update();
        }
        assert!(!finished(&app));
        app.update(); // ip_door.closetoopen.ani crosses 0.70 s in PostUpdate.
        assert!(finished(&app));
        // Client holds leave the completed transition pending until the first live pass.
        crate::scripting::rules::rules_mut(app.world_mut()).set_paused(true, false);
        app.world_mut().run_schedule(crate::scripting::world_pass::ClientPass);
        assert!(
            crate::scripting::rules::rules(app.world())
                .placeable(door)
                .unwrap()
                .transition_playing()
        );
        crate::scripting::rules::rules_mut(app.world_mut()).set_paused(false, false);
        app.world_mut().run_schedule(First);
        app.world_mut().run_schedule(Update);
        let rules = crate::scripting::rules::rules(app.world());
        let standing = rules.standing(door).unwrap();
        assert!(paragon_core::world::interact::interactive(standing));
        assert!(
            is_usable_now(rules.placeable(door), standing),
            "the finished door still blocks the pick"
        );
    }

    /// When a placeable's transition that does not loop has played out and its new state has no idle to follow it, the
    /// transition shall end all the same: the placeable is usable again. [CCPlaceable::ForScript_SetPlaceableState
    /// 0x0074F9D0: +0x6CC set for a transition that does not loop, `SetNextAnimation` only for a state animation;
    /// CCPlaceable::OnAnimEventAnimationDone 0x0074D200: +0x6CC cleared]
    #[test]
    fn a_transition_with_no_idle_after_it_ends() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        let (door, drawing) = opening_door(&mut app, &install);
        let object = crate::scripting::rules::rules(app.world()).entity_of(door).unwrap();
        app.insert_resource(crate::world::level::Install(install))
            .init_resource::<Time>()
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<Assets<AnimationGraph>>()
            .add_systems(
                Update,
                (crate::creature::clipset::finish_world_clips, placeable_looks).chain(),
            );
        app.update();
        assert!(app.world().get::<Placeable>(object).unwrap().transition_playing());
        let rows = app.world().get::<PlayingRows>(object).unwrap();
        assert_ne!(rows.current(), rows.next(), "the first draw must show the transition");
        let node = app.world().get::<ClipSet>(drawing).unwrap().main().unwrap();
        // Remove the follow-up clip, then end the actual transition.
        app.world_mut().get_mut::<PlayingRows>(object).unwrap().set_next(0);
        app.world_mut().get_mut::<AnimationPlayer>(drawing).unwrap().stop(node);
        app.update();
        assert!(!app.world().get::<Placeable>(object).unwrap().transition_playing());
        assert!(!app.world().get::<Placeable>(object).unwrap().door_moving());
    }
}
