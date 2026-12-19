use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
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
use crate::creature::model_parts::{CrustHook, WeaponHolder, collect_owner_hooks};
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::{Naming, named_in};
use crate::vector::ToCore;

/// Read-only figure hierarchy queries shared by bone discovery and live eye-hook lookup (disjoint from
/// `LookFrame::figures`).
#[derive(SystemParam)]
struct FigureHierarchy<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    animated_by: Query<'w, 's, (), With<bevy::animation::AnimatedBy>>,
    crust_hooks: Query<'w, 's, &'static CrustHook>,
    weapon_holders: Query<'w, 's, (), With<WeaponHolder>>,
    globals: Query<'w, 's, &'static GlobalTransform>,
    level_roots: Query<'w, 's, Entity, With<crate::world::level::LevelRoot>>,
}

impl FigureHierarchy<'_, '_> {
    fn to_level(&self) -> bevy::math::Affine3A {
        self.level_roots
            .single()
            .ok()
            .and_then(|root| self.globals.get(root).ok())
            .map_or(bevy::math::Affine3A::IDENTITY, |g| g.affine().inverse())
    }

    /// Collects a figure's skeleton bone entities by lowercase name (stopping at held [`WeaponHolder`] subtrees and
    /// preferring skeleton nodes carrying `AnimatedBy` over duplicate merged-part nodes).
    fn collect_bones(&self, figure: Entity, out: &mut HashMap<String, Entity>) {
        out.clear();
        let mut stack = Vec::new();
        if let Ok(direct) = self.children.get(figure) {
            stack.extend(direct.iter().rev());
        }
        while let Some(node) = stack.pop() {
            if self.weapon_holders.contains(node) {
                continue;
            }
            if let Ok(name) = self.names.get(node) {
                let key = name.as_str().to_ascii_lowercase();
                let is_skel = self.animated_by.contains(node);
                match out.entry(key) {
                    bevy::platform::collections::hash_map::Entry::Vacant(slot) => {
                        slot.insert(node);
                    }
                    bevy::platform::collections::hash_map::Entry::Occupied(mut slot) => {
                        if is_skel && !self.animated_by.contains(*slot.get()) {
                            slot.insert(node);
                        }
                    }
                }
            }
            if let Ok(kids) = self.children.get(node) {
                stack.extend(kids.iter().rev());
            }
        }
    }

    /// Builds a [`ModelPose`] from an unmapped `.utc` cutscene figure's live [`CrustHook`] descendants (matching
    /// `places_to_world`'s level-space transform conversion) when no script `ModelState` holds posed hooks for it.
    fn live_eye_pose(
        &self,
        actor_entity: Entity,
        actor_turn: paragon_core::math::Quat,
        to_level: bevy::math::Affine3A,
        collected: &mut Vec<(u8, Entity)>,
        hooks: &mut Vec<(i32, paragon_core::math::Vec3, paragon_core::math::Quat)>,
    ) -> Option<ModelPose> {
        collect_owner_hooks(
            collected,
            actor_entity,
            &self.children,
            &self.crust_hooks,
            &self.weapon_holders,
        );
        if collected.is_empty() {
            return None;
        }
        hooks.clear();
        for &(id, node) in collected.iter() {
            let Ok(global) = self.globals.get(node) else {
                continue;
            };
            let at = to_level.transform_point3(global.translation());
            let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
            hooks.push((i32::from(id), at.core(), turn.core()));
        }
        if hooks.is_empty() {
            return None;
        }
        Some(ModelPose {
            hooks: std::mem::take(hooks),
            turn: actor_turn,
        })
    }
}

/// Hear the creature's look-at writes, place its eyes, and update its aim before the animation draws its bones.
pub(crate) fn update_look_at(
    frame: Option<LookFrame>,
    objects: Option<LookObjects>,
    mut tracks: Local<HashMap<Entity, Track>>,
    mut hooks: Local<Vec<(i32, paragon_core::math::Vec3, paragon_core::math::Quat)>>,
    mut raw_hooks: Local<Vec<(u8, Entity)>>,
    mut figure_bones: Local<HashMap<String, Entity>>,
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
    let to_level = f.hierarchy.to_level();
    let mut cut = f
        .cutscenes
        .as_mut()
        .and_then(|c| c.bypass_change_detection().playing.as_mut());
    tracks.clear();
    if let Some(cut) = &cut {
        tracks.extend(cut.headtracks().into_iter().map(|(entity, track, target)| {
            let eyes = if let Some(t) = target {
                f.places.get(t).ok().map(|at| {
                    let position = at.translation.core();
                    let object = f.creatures.get(t).ok().and_then(|(n, _, _)| named_in(&f.ids, n));
                    let owner = object.and_then(|id| objects.table.entity(id));
                    if let Some((owner, model)) = owner
                        .filter(|&e| objects.objects.contains(e))
                        .and_then(|e| objects.models.get(e).ok().map(|m| (e, m)))
                    {
                        // Only the position from GetModelPlacement is read for the target.
                        if !objects.creatures.contains(owner) {
                            return position;
                        }
                        return eyes_from_model(&Place::new(OBJECT_INVALID, position), model, None);
                    }
                    // Unmapped `.utc` cutscene figure (`assembledEntity`, `object == None`): inspect its live eye hook
                    // (crust hook 5) if present; otherwise fall back directly to `position` (zero offset, matching
                    // `Actor::GetModelPlacement` 0x007D07A0).
                    if let Some(pose) =
                        f.hierarchy
                            .live_eye_pose(t, at.rotation.core(), to_level, &mut raw_hooks, &mut hooks)
                    {
                        let placement =
                            object_eye_placement(Some(&pose), position, orientation_of(at).core(), None, None);
                        *hooks = pose.hooks;
                        return placement.position;
                    }
                    position
                })
            } else {
                // Empty / undrawn target actor (camera or dummy point): aim at exact `track.target_position`.
                track.target_position
            };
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
    for (figure_entity, of, mut figure_look, lods) in &mut f.figures {
        let entity = of.0;
        // A step expires even if the figure's owner updates its own look-at.
        let cut_steps = cut.as_mut().map_or_default(|cut| cut.take_head_steps(entity));
        if figure_look.by_owner {
            continue;
        }
        let animated = f.performers.get(entity).ok();
        let tree_stamp = animated.map(|(p, _)| p.clips.trees().stamp());
        if figure_look.needs_clip_sync(tree_stamp)
            && let Some(install) = f.install.as_deref()
        {
            f.hierarchy.collect_bones(figure_entity, &mut figure_bones);
            figure_look.sync_clips(&install.0, animated.map(|(p, _)| p.clips.trees()), &figure_bones);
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
            })
            .or_else(|| {
                if object.is_some() {
                    return None;
                }
                f.hierarchy
                    .live_eye_pose(entity, at.rotation.core(), to_level, &mut raw_hooks, &mut hooks)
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
        // placement (`GetModelPlacement` 0x007D07A0: the model's eyes, else its own place and whole turn). Bound
        // cutscene actors without headtracking do not run `place_eyes` (`BindObjectForScene` 0x007F2460 disables
        // `LookAt::Update`). Any unbound creature is placed from the model each update (core's `LookAt::place_eyes`).
        let bound_acting = look.is_bound() && acting;
        let mut forward = paragon_core::math::Vec3::new(0.0, 1.0, 0.0);
        let playing_cut = cut.as_deref_mut().filter(|_| bound_acting);
        match playing_cut {
            Some(cut) => {
                if cut.take_reset_to_neutral(entity) {
                    look.reset_for_cut();
                }
                if let Some((realign, true)) = cut.take_realign(entity) {
                    let actor = get_model_placement(
                        pose.as_ref(),
                        Some(look.parts()),
                        at.translation.core(),
                        at.rotation.core(),
                    );
                    look.realign(&actor, realign);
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
            Entity,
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
    hierarchy: FigureHierarchy<'w, 's>,
}
