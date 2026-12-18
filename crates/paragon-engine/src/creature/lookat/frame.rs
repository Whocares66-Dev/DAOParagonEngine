use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::look_at::{
    AttackSlot, EYE_HOOKS, ModelPose, attack_slot_from_target, eyes_from_model, get_model_placement,
    model_level_at_most_2_or_null, object_eye_placement,
};
use paragon_core::animation::looking::{Heard, Look, LookAtWrites, Track, hear_look_at, update_look_at_frame};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::effects::projectiles::Projectile;
use paragon_core::game::end_shared::LoadedShots;
use paragon_core::random::Randoms;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::ActiveHero;
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::{ObjectId, Objects};

use super::ActorReset;
use super::rig::{LookAt, orientation_of};
use crate::conversation::cutscene::{Acting, Cutscenes};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::{Naming, named_in};
use crate::vector::ToCore;

/// Hear the creature's look-at writes, place its eyes, and update its aim before the animation draws its bones.
pub(crate) fn update_look_at(
    frame: Option<LookFrame>,
    objects: Option<LookObjects>,
    mut tracks: Local<HashMap<Entity, Track>>,
    mut hooks: Local<Vec<(i32, paragon_core::math::Vec3, paragon_core::math::Quat)>>,
) {
    let (Some(mut f), Some(objects)) = (frame, objects) else {
        return;
    };
    let hero = f.hero.0;
    let frame_dt = f.time.delta_secs();
    let leader = f.controlled.iter().next().map(|drawn| {
        drawn
            .and_then(|d| f.ids.get(d.0).ok())
            .map_or(OBJECT_INVALID, |id| id.0)
    });
    let player = leader.unwrap_or(hero);
    let talking = f.dialogue.as_ref().is_some_and(|d| d.is_playing());
    let world_runs = f.mode.as_ref().is_none_or(|m| m.runs_world());
    let data = InstallData::of(f.install.as_deref().map(|install| install.0.as_ref()));
    let mut cut = f
        .cutscenes
        .as_mut()
        .and_then(|c| c.bypass_change_detection().playing.as_mut());
    tracks.clear();
    if let Some(cut) = &cut {
        tracks.extend(cut.headtracks().into_iter().map(|(entity, track, target)| {
            let eyes = target.and_then(|t| {
                let at = f.places.get(t).ok()?;
                let object = f.creatures.get(t).ok().and_then(|(n, _, _)| named_in(&f.ids, n));
                let entity = object.and_then(|id| objects.table.entity(id));
                let position = at.translation.core();
                if let Some(model) = entity.and_then(|e| objects.models.get(e).ok()) {
                    return Some(eyes_from_model(&Place::new(OBJECT_INVALID, position), model, None));
                }
                // GetModelPlacement (0x007D07A0) also targets cut-only props. Their hooks have
                // no script ModelState. A marker without a hook gives its own position.
                let hook = EYE_HOOKS.into_iter().find_map(|id| {
                    f.children.iter_descendants(t).find_map(|node| {
                        let (hook, global) = f.hooks.get(node).ok()?;
                        (i32::from(hook.0) == id).then_some(global.translation())
                    })
                });
                Some(hook.map_or(position, |point| {
                    f.level
                        .single()
                        .map_or(point, |root| root.affine().inverse().transform_point3(point))
                        .core()
                }))
            });
            (
                entity,
                Track {
                    start: track.start,
                    speed: track.speed,
                    eyes,
                },
            )
        }));
    }
    for (of, mut figure_look, lods) in &mut f.figures {
        let entity = of.0;
        // A step expires even if the figure's owner updates its own look-at.
        let cut_steps = cut.as_mut().map_or_default(|cut| cut.take_head_steps(entity));
        if figure_look.by_owner {
            continue;
        }
        let (Ok((naming, acting, gate)), Ok(at)) = (f.creatures.get(entity), f.places.get(entity)) else {
            continue;
        };
        let object = named_in(&f.ids, naming);
        let owner = object.and_then(|id| objects.table.entity(id));
        let model = owner.and_then(|e| objects.models.get(e).ok());
        let written = owner.and_then(|e| objects.writes.get(e).ok().map(|(_, written)| written));
        // Throttling controls eye placement and turning. A queued release, enable or resume must
        // still reach the look-at before LookAtWrites is drained, including for a hidden actor.
        let listed = object.is_none() || model.is_some_and(|m| m.scene.listed());
        let gated_dt = if !listed {
            None
        } else if acting {
            Some(frame_dt)
        } else if !world_runs {
            None
        } else {
            crate::creature::update_gate::UpdateGate::dt(gate, frame_dt)
        };
        if gated_dt.is_none() && written.is_none() && !f.resets.contains(entity) {
            continue;
        }
        let look = &mut figure_look.look;
        let animated = f.performers.get(entity).ok();
        let playing = animated
            .and_then(|_| f.rows.of(entity))
            .map(paragon_core::animation::playing::PlayingRows::current);
        let heard = Heard {
            object,
            talking,
            acting,
            actor_reset: f.resets.get(entity).ok().map(|r| r.participant),
            combat_trees: animated.is_some_and(|(p, _)| p.clips.combat_trees()),
            playing,
            disables_look_at: match (data.as_ref(), playing) {
                (Some(data), Some(row)) => paragon_core::game::performing::disables_look_at(data, row),
                _ => false,
            },
        };
        if heard.actor_reset.is_some() {
            f.commands.entity(entity).remove::<ActorReset>();
        }
        let shots = owner.and_then(|e| objects.shots.get(e).ok());
        hear_look_at(look, &heard, shots, written);
        let Some(gated_dt) = gated_dt else { continue };
        let dt = gated_dt.min(0.1);
        let dead = owner.is_some_and(|e| {
            objects
                .objects
                .get(e)
                .is_ok_and(|o| is_dead_creature(o, objects.properties.get(e).ok()))
        });
        let level = object.map(|_| lods.map_or(-1, crate::creature::model_lod::ModelLods::level));
        let far = !model_level_at_most_2_or_null(level);
        let pose = model
            .filter(|_| owner.is_some_and(|e| objects.creatures.contains(e)))
            .filter(|m| !m.posed.crust_nodes.is_empty())
            .map(|m| {
                hooks.clear();
                hooks.extend(m.posed.crust_nodes.iter().enumerate().map(|(i, &(id, at))| {
                    let turn = m
                        .posed
                        .crust_turns
                        .get(i)
                        .copied()
                        .unwrap_or(paragon_core::math::Quat::IDENTITY);
                    (id, at, turn)
                }));
                ModelPose {
                    hooks: std::mem::take(&mut *hooks),
                    turn: m.posed.model_turn.unwrap_or(paragon_core::math::Quat::IDENTITY),
                }
            });
        let placement = object_eye_placement(
            pose.as_ref(),
            at.translation.core(),
            orientation_of(at).core(),
            Some(look.parts()),
            None,
        );
        // A head-tracking actor a cut has bound: the crossing's reset (0x007D8692 and 0x007D86A0), then placed as
        // `RealignOrientation` places it (0x007D0850, which `UpdateBetweenCategories` calls at 0x007D871F for an actor
        // `HasHeadtrackingAction` says has one, 0x007D86B9): at a step that made the call only, from the actor's
        // placement (`GetModelPlacement` 0x007D07A0: the model's eyes, else its own place and whole turn). Any other is
        // placed from the model each update (core's `LookAt::place_eyes`).
        let bound_acting = look.is_bound() && acting;
        let mut forward = paragon_core::math::Vec3::new(0.0, 1.0, 0.0);
        let playing_cut = cut.as_deref_mut().filter(|_| bound_acting);
        match playing_cut {
            Some(cut) => {
                if cut.take_reset_to_neutral(entity) {
                    look.reset_for_cut();
                }
                match cut.take_realign(entity) {
                    Some((realign, true)) => {
                        let actor = get_model_placement(
                            pose.as_ref(),
                            Some(look.parts()),
                            at.translation.core(),
                            at.rotation.core(),
                        );
                        look.realign(&actor, realign);
                    }
                    Some((_, false)) => {}
                    None => forward = look.place_eyes(&placement, dead, far),
                }
            }
            None => forward = look.place_eyes(&placement, dead, far),
        }
        let step = Look {
            object,
            dt,
            eye: placement.position,
            forward,
            dead,
            far,
            player,
            track: tracks.get(&entity).copied().filter(|_| acting),
            cut_steps: &cut_steps,
        };
        if let Some(pose) = pose {
            *hooks = pose.hooks;
        }
        update_look_at_frame(look, &step, &mut f.random, |[conversation, cursor, glance]| {
            let attack = match (object, owner, shots) {
                (Some(id), Some(owner), Some(shots)) if objects.objects.contains(owner) => {
                    let target = objects.creatures.get(owner).ok().and_then(|c| c.combat.attack_target());
                    let projectile = shots
                        .queue
                        .first()
                        .and_then(|&id| objects.table.entity(id))
                        .and_then(|e| objects.projectiles.get(e).ok());
                    attack_slot_from_target(id, target, projectile)
                }
                _ => AttackSlot::default(),
            };
            [attack.slot, conversation, cursor, glance].map(|id| {
                let target = objects.table.entity(id.filter(|&id| id != OBJECT_INVALID)?)?;
                if !objects.objects.contains(target)
                    || objects.creatures.get(target).is_ok_and(|c| c.concealment.stealthed())
                {
                    return None;
                }
                let at = objects.positions.get(target).ok()?;
                let model = objects.models.get(target).ok()?;
                Some(eyes_from_model(at, model, Some(&attack.aim)))
            })
        });
    }
    for (object, _) in &objects.writes {
        f.commands.entity(object).try_remove::<LookAtWrites>();
    }
}

#[derive(SystemParam)]
pub(crate) struct LookObjects<'w, 's> {
    table: Res<'w, Objects>,
    objects: Query<'w, 's, &'static Object>,
    properties: Query<'w, 's, &'static CreatureProperties>,
    creatures: Query<'w, 's, &'static CreatureData>,
    models: Query<'w, 's, &'static ModelState>,
    positions: Query<'w, 's, &'static Place>,
    projectiles: Query<'w, 's, &'static Projectile>,
    shots: Query<'w, 's, &'static LoadedShots>,
    writes: Query<'w, 's, (Entity, &'static LookAtWrites)>,
}

/// What the look-at's frame reads of the app: the clock, the conversation and the cut, each figure and its creature,
/// and the actors' resets it lets go.
#[derive(SystemParam)]
pub(crate) struct LookFrame<'w, 's> {
    time: Res<'w, Time>,
    hero: Res<'w, ActiveHero>,
    install: Option<Res<'w, crate::world::level::Install>>,
    random: ResMut<'w, Randoms>,
    ids: Query<'w, 's, &'static ObjectId>,
    dialogue: Option<Res<'w, Dialogue>>,
    cutscenes: Option<ResMut<'w, Cutscenes>>,
    mode: Option<Res<'w, paragon_core::game_modes::game_mode_controller::GameModeController>>,
    figures: Query<
        'w,
        's,
        (
            &'static crate::creature::figure::FigureOf,
            &'static mut LookAt,
            Option<&'static crate::creature::model_lod::ModelLods>,
        ),
    >,
    creatures: Query<
        'w,
        's,
        (
            Naming,
            Has<Acting>,
            Option<&'static crate::creature::update_gate::UpdateGate>,
        ),
    >,
    resets: Query<'w, 's, &'static ActorReset>,
    commands: Commands<'w, 's>,
    performers: Query<'w, 's, (&'static crate::scripting::performer::Performer, &'static ClipSet)>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    controlled: Query<'w, 's, Option<&'static Draws>, With<crate::movement::follow::Controlled>>,
    places: Query<'w, 's, &'static Transform, Without<LookAt>>,
    children: Query<'w, 's, &'static Children>,
    hooks: Query<
        'w,
        's,
        (
            &'static crate::creature::model_parts::CrustHook,
            &'static GlobalTransform,
        ),
    >,
    level: Query<'w, 's, &'static GlobalTransform, With<crate::world::level::LevelRoot>>,
}
