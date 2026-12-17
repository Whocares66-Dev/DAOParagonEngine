use super::PlaceableRest;
use crate::scripting::Draws;
use bevy::ecs::system::{Command, SystemParam};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use std::sync::Arc;

/// The look a placeable's model plays (the count of the core's ask, `Placeable::look`), and the idle that follows a
/// transition under way.
#[derive(Component)]
struct Shown {
    asked: u32,
    idle: Option<AnimationNodeIndex>,
    transition: Option<AnimationNodeIndex>,
}

/// A placeable's clip for an animation, as Bevy's against its nodes' rest; with `sounds`, its PlaceableSound events (a
/// transition's: the state's idle loops, and a door's `open` idle names ClosedToOpened at 0 s as its `closetoopen`
/// does, so only the change sounds; inferred).
fn clip_of(
    install: &paragon_assets::Index,
    tree: &str,
    animation: i32,
    rest: &HashMap<String, Vec3>,
    sounds: bool,
) -> Option<AnimationClip> {
    let file = install.anim_clip_in_tree(tree, animation)?;
    let clip = paragon_data::animation_clips::read_clip(install, &file).ok()?;
    let mut made = crate::creature::anim::bevy_clip(&clip, rest);
    if sounds {
        crate::audio::creature_sound::add_placeable_events(install, &file, &mut made);
    }
    Some(made)
}

/// Each drawn placeable plays what its state machine asks (`paragon_core::world::objects::placeable::Look`, the play
/// calls of `ForScript_SetPlaceableState` 0x0074F9D0): a transition then the state's idle, or the idle at once. The end
/// of a transition is told back (`OnAnimEventAnimationDone` 0x0074D200) after all looks have been played.
pub(super) fn placeable_looks(
    Looks {
        mut commands,
        install,
        objects,
        mut clips,
        mut graphs,
        mut placeables,
        mut kinds,
    }: Looks,
    mut ended: Local<Vec<u32>>,
) {
    // The placeables whose animation ended this frame: `CCPlaceable::OnAnimEventAnimationDone` (0x0074D200) runs for
    // each.
    for (entity, drawn, rest, shown, player) in &mut placeables {
        let Ok((object, model, placeable)) = objects.get(drawn.0) else {
            continue;
        };
        let appearance = model.appearance;
        let object = object.id;
        let Some((asked, look)) = placeable.look() else {
            continue;
        };
        let first = shown.is_none();
        // The ask already played: a transition played out goes on to the idle it leads to.
        if let (Some(mut shown), Some(mut player)) = (shown, player)
            && shown.asked == asked
        {
            // A transition with no idle after it (`SetNextAnimation` not called for a state with no animation) holds
            // its last frame, and ends all the same.
            if let Some(transition) = shown.transition
                && player
                    .animation(transition)
                    .is_none_or(bevy::animation::ActiveAnimation::is_finished)
            {
                if let Some(idle) = shown.idle {
                    player.stop(transition).play(idle).repeat();
                }
                shown.transition = None;
                ended.push(object);
            }
            continue;
        }
        // The state table is the type's StateController; a type with no blend tree (the area transitions', #586) has no
        // clip to play, so its changes end where they are made (below).
        let Some((controller, tree)) = kinds
            .entry(appearance)
            .or_insert_with(|| {
                paragon_data::placeable_types::state_controller_of(&install.0, appearance).map(|controller| {
                    let tree = paragon_data::placeable_types::blend_tree_of(&install.0, appearance).map(|mut tree| {
                        if !tree.ends_with(".anb") {
                            tree.push_str(".anb");
                        }
                        tree
                    });
                    (controller, tree)
                })
            })
            .as_ref()
        else {
            continue;
        };
        let state = placeable.state();
        let mut graph = AnimationGraph::new();
        let mut add = |animation: Option<i32>, sounds: bool| {
            animation
                .and_then(|a| clip_of(&install.0, tree.as_deref()?, a, &rest.0, sounds))
                .map(|clip| graph.add_clip(clips.add(clip), 1.0, graph.root))
        };
        let idle = add(
            paragon_data::placeable_types::animation_of(&install.0, controller, state, state),
            false,
        );
        // A model drawn for the first time shows its state's idle at once, whatever was asked before it was drawn.
        let from = match look {
            paragon_core::world::objects::placeable::Look::Transition { from, .. } if !first => Some(from),
            _ => None,
        };
        let transition = from.and_then(|from| {
            add(
                paragon_data::placeable_types::animation_of(&install.0, controller, from, state),
                true,
            )
        });
        let mut player = AnimationPlayer::default();
        match (transition, idle) {
            (Some(t), _) => _ = player.play(t),
            (_, Some(i)) => _ = player.play(i).repeat(),
            _ => {}
        }
        // A state with no transition clip has none to end (INFERRED, #169: the exe reaches the done handler through the
        // state's own animation's end events, which this host does not raise), so the change itself is taken as its
        // end.
        // A state change made before the placeable was first drawn plays no transition here, so its transition byte
        // (+0x6CC) is cleared as the animation's end would (0x0074D200) rather than left to keep the placeable from
        // being picked.
        if (from.is_some() && transition.is_none()) || (first && placeable.transition_playing()) {
            ended.push(object);
        }
        commands.entity(entity).insert((
            player,
            AnimationGraphHandle(graphs.add(graph)),
            Shown {
                asked,
                idle,
                transition,
            },
        ));
    }
    if !ended.is_empty() {
        commands.queue(FinishedAnimations {
            ids: std::mem::take(&mut *ended),
            install: install.0.clone(),
        });
    }
}

struct FinishedAnimations {
    ids: Vec<u32>,
    install: Arc<paragon_assets::Index>,
}

impl Command for FinishedAnimations {
    type Out = ();

    fn apply(self, world: &mut World) {
        // The completion rule clears private transition flags and can fade and queue a dead placeable for removal.
        let data = crate::scripting::install_data::InstallData::new(&self.install, None);
        let rules = paragon_core::world::World::from_ecs_mut(world);
        for id in self.ids {
            paragon_core::world::objects::placeable::placeable_animation_done(rules, &data, id);
        }
    }
}

/// What the placeables' looks read and play: the install's clips, the objects' asks, the drawn placeables and the
/// kinds' state controllers read so far.
#[derive(SystemParam)]
pub(super) struct Looks<'w, 's> {
    commands: Commands<'w, 's>,
    install: Res<'w, crate::world::level::Install>,
    objects: Query<'w, 's, (&'static Object, &'static ModelState, &'static Placeable)>,
    clips: ResMut<'w, Assets<AnimationClip>>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    placeables: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static PlaceableRest,
            Option<&'static mut Shown>,
            Option<&'static mut AnimationPlayer>,
        ),
    >,
    kinds: Local<'s, HashMap<i32, Option<(String, Option<String>)>>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::scripting::machine::{Machine, Op, Script};
    use paragon_core::scripting::value::Value;
    use paragon_core::world::state::object::ObjectType;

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
        let rules = paragon_core::world::World::install(app.world_mut());
        let door = rules.add(ObjectType::Placeable, "gate", "", rules.module(), default());
        // A door of appearance 7 (StateCnt_Door: row 0 closed, row 2 open), closed.
        rules.model_state_mut(door).unwrap().appearance = 7;
        crate::scripting::install_data::with_install_data(rules, &install, |f| {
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
        let shown = Shown {
            asked: placeable.look().unwrap().0,
            idle: None,
            transition: Some(AnimationGraph::new().root),
        };
        let object = rules.entity_of(door).unwrap();
        let drawing = app
            .world_mut()
            .spawn((
                Draws(object),
                PlaceableRest(default()),
                shown,
                AnimationPlayer::default(),
            ))
            .id();
        app.insert_resource(crate::world::level::Install(install))
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<Assets<AnimationGraph>>()
            .add_systems(Update, placeable_looks);
        app.update();
        assert!(!app.world().get::<Placeable>(object).unwrap().transition_playing());
        assert!(app.world().get::<Shown>(drawing).unwrap().transition.is_none());
    }
}
