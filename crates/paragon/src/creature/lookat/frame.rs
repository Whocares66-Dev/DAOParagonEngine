use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::animation::look_at::{
    AttackSlot, ModelPose, attack_slot_from_target, eyes_from_model, get_model_placement,
    model_level_at_most_2_or_null, object_eye_placement,
};
use paragon_core::animation::looking::{Heard, Look, LookAtWrites, Track, hear_look_at, update_look_at_frame};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::effects::projectiles::Projectile;
use paragon_core::game::end_shared::LoadedShots;
use paragon_core::random::Randoms;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::ActiveHero;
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

/// Where a cut's head tracking looks on an actor that is no creature of the script world (no model's eyes to find):
/// above its place.
const NO_MODEL_EYES: f32 = 1.6;

/// The conversation's pair at a line with no cut: its speaker and the controlled creature, each the other's slot 1
/// (ShowLine 0x0068E60A-0x0068E6EB). The speaker's partner is the camera's (`GetCameraPartner` 0x0068D270: the
/// controlled creature, unless it owns the conversation, and then the hero,
/// `paragon_core::game_modes::staging::partner_is`).
fn talk_pair(dialogue: Option<&Dialogue>, hero: u32, controlled: u32) -> Option<(u32, u32)> {
    let dialogue = dialogue?;
    // A line's cut and a slideshow's line set no look-at (`ShowLine` 0x0068E476, core's `Playing::sets_look_ats`).
    if !dialogue.sets_look_ats() {
        return None;
    }
    let partner = paragon_core::game_modes::staging::partner_is(
        controlled,
        dialogue.owner().unwrap_or(OBJECT_INVALID),
        hero,
        OBJECT_INVALID,
    );
    Some((dialogue.speaker()?, partner))
}

/// Core's health property is read through its world API. Keep just the dead owners for the look-at pass.
#[derive(Resource, Default)]
pub(super) struct DeadLookOwners(HashSet<u32>);

pub(super) fn read_dead_look_owners(
    mut access: ParamSet<(&World, ResMut<DeadLookOwners>)>,
    figures: Query<&crate::creature::figure::FigureOf, With<LookAt>>,
    naming: Query<Naming>,
    ids: Query<&ObjectId>,
    mut dead: Local<HashSet<u32>>,
) {
    dead.clear();
    if !figures.is_empty() {
        let world = access.p0();
        if crate::scripting::rules::has_rules(world) {
            let script = paragon_core::world::World::from_ecs(world);
            dead.extend(
                figures
                    .iter()
                    .filter_map(|of| named_in(&ids, naming.get(of.0).ok()?))
                    .filter(|&id| script.creature_dead(id)),
            );
        }
    }
    std::mem::swap(&mut access.p1().0, &mut dead);
}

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
    let dt = f.time.delta_secs().min(0.1);
    let leader = f.controlled.iter().next().map(|drawn| {
        drawn
            .and_then(|d| f.ids.get(d.0).ok())
            .map_or(OBJECT_INVALID, |id| id.0)
    });
    let player = leader.unwrap_or(hero);
    let talking = f.dialogue.as_ref().is_some_and(|d| d.is_playing());
    let line = talk_pair(f.dialogue.as_deref(), hero, leader.unwrap_or(OBJECT_INVALID));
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
                let object = f.creatures.get(t).ok().and_then(|(n, _)| named_in(&f.ids, n));
                let entity = object.and_then(|id| objects.table.entity(id));
                let position = at.translation.core();
                let Some((owner, model)) = entity
                    .filter(|&e| objects.objects.contains(e))
                    .and_then(|e| objects.models.get(e).ok().map(|m| (e, m)))
                else {
                    return Some(position + paragon_core::math::Vec3::Z * NO_MODEL_EYES);
                };
                // Only the position from GetModelPlacement is read for the target.
                if !objects.creatures.contains(owner) {
                    return Some(position);
                }
                Some(eyes_from_model(&Place::new(OBJECT_INVALID, position), model, None))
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
    for (figure, of, mut figure_look, lods) in &mut f.figures {
        let entity = of.0;
        // A step expires even if the figure's owner updates its own look-at.
        let cut_steps = cut.as_mut().map_or_default(|cut| cut.take_head_steps(entity));
        if figure_look.by_owner {
            continue;
        }
        let (Ok((naming, acting)), Ok(at)) = (f.creatures.get(entity), f.places.get(entity)) else {
            continue;
        };
        let object = named_in(&f.ids, naming);
        let owner = object.and_then(|id| objects.table.entity(id));
        let model = owner.and_then(|e| objects.models.get(e).ok());
        let written = owner.and_then(|e| objects.writes.get(e).ok().map(|(_, written)| written));
        if let Some(id) = object.filter(|_| !model.is_some_and(|m| m.scene.listed())) {
            // Core exposes the writes-only path through the world for figures outside the client list.
            if written.is_some() {
                f.commands.run_system_cached_with(take_writes, (figure, id));
            }
            continue;
        }
        let look = &mut figure_look.look;
        let animated = f.performers.get(entity).ok();
        let playing = animated
            .and_then(|_| f.rows.of(entity))
            .map(paragon_core::animation::playing::PlayingRows::current);
        let heard = Heard {
            object,
            line,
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
        let dead = object.is_some_and(|id| f.dead.0.contains(&id));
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

fn take_writes(In((figure, id)): In<(Entity, u32)>, mut access: ParamSet<(&World, Query<&mut LookAt>)>) {
    let world = access.p0();
    let Some(mut look) = world.get::<LookAt>(figure).map(|f| f.look.clone()) else {
        return;
    };
    look.take_writes(paragon_core::world::World::from_ecs(world), id);
    if let Ok(mut figure) = access.p1().get_mut(figure) {
        figure.look = look;
    }
}

#[derive(SystemParam)]
pub(crate) struct LookObjects<'w, 's> {
    table: Res<'w, Objects>,
    objects: Query<'w, 's, (), With<Object>>,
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
    dead: Res<'w, DeadLookOwners>,
    ids: Query<'w, 's, &'static ObjectId>,
    dialogue: Option<Res<'w, Dialogue>>,
    cutscenes: Option<ResMut<'w, Cutscenes>>,
    figures: Query<
        'w,
        's,
        (
            Entity,
            &'static crate::creature::figure::FigureOf,
            &'static mut LookAt,
            Option<&'static crate::creature::model_lod::ModelLods>,
        ),
    >,
    creatures: Query<'w, 's, (Naming, Has<Acting>)>,
    resets: Query<'w, 's, &'static ActorReset>,
    commands: Commands<'w, 's>,
    performers: Query<'w, 's, (&'static crate::scripting::performer::Performer, &'static ClipSet)>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    controlled: Query<'w, 's, Option<&'static Draws>, With<crate::movement::follow::Controlled>>,
    places: Query<'w, 's, &'static Transform, Without<LookAt>>,
}
