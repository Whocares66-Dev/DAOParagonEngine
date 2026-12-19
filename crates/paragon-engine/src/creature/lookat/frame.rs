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
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    level_roots: Query<'w, 's, Entity, With<crate::world::level::LevelRoot>>,
}

impl FigureHierarchy<'_, '_> {
    fn to_level(&self) -> bevy::math::Affine3A {
        self.level_roots
            .single()
            .ok()
            .and_then(|root| crate::transforms::world_transform(&self.transforms, root))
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
            let Some(global) = crate::transforms::world_transform(&self.transforms, node) else {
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
                    if let Some(model) = owner
                        .filter(|&e| objects.objects.contains(e))
                        .and_then(|e| objects.models.get(e).ok())
                    {
                        // Only the position from GetModelPlacement (0x007D07A0) is read for the target, using hooks
                        // (5, 6, 1) for both creatures and script placeables.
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
        // Pass the full gathered time from `UpdateGate::dt` (`ThrottleUpdate` 0x006A5200 ->
        // `UpdateLookAt` 0x0069EAF0 applies no 0.1 s clamp, so throttled LOD-2 creatures step
        // their turn angles and glance countdown by the full >= 0.2 s interval).
        let Some(dt) = gated_dt else { continue };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::figure::FigureOf;
    use crate::creature::model_lod::ModelLods;
    use crate::creature::update_gate::{ClientAiMaster, gate};
    use crate::scripting::rules;
    use crate::scripting::world_pass::{ClientPass, schedule};
    use paragon_core::animation::look_at::{Globals, Which};
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::state::timer::WorldClock;

    /// Regression (INV48-01): a throttled off-screen LOD-2 creature accumulates `>= 0.2 s` between
    /// passing updates in `UpdateGate` (`ThrottleUpdate` 0x006A5200 -> `UpdateLookAt` 0x0069EAF0).
    /// `update_look_at` must advance by the full gathered `dt` without clamping to 0.1 s, both for
    /// part turn angles (`speed * dt`) and for glance countdown (`(dt * 1000) as i32`).
    #[test]
    fn throttled_lod2_look_at_advances_by_full_gathered_dt_without_clamping() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<ClientAiMaster>()
            .add_schedule(schedule(ClientPass))
            .add_systems(ClientPass, (gate, update_look_at).chain());
        crate::creature::model_lod::register(&mut app);

        let (npc, hero) = {
            let mut rules_world = paragon_core::world::World::default();
            let area = rules_world.add(ObjectType::Area, "a", "a", rules_world.module(), Default::default());
            let hero = rules_world.hero();
            rules_world.place_mut(hero).unwrap().area = area;
            // Place hero at 45° to the right within 5 m glance range.
            rules_world.place_mut(hero).unwrap().position = paragon_core::math::Vec3::new(2.0, 2.0, 0.0);
            let npc = rules_world.add(
                ObjectType::Creature,
                "guard",
                "guard",
                area,
                paragon_core::math::Vec3::ZERO,
            );
            rules_world.model_state_mut(npc).unwrap().shown_automatic = false;
            rules_world.creature_mut(npc).unwrap().model_levels.level = Some(2);
            rules_world.look_at(npc).unwrap().set_conversation_target(Some(hero));
            rules::rules_into(app.world_mut(), rules_world);
            (npc, hero)
        };

        // Spawn NPC drawing + off-screen LOD-2 figure (`ViewVisibility::HIDDEN` -> throttled at 0.2 s gap).
        let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), npc, Transform::IDENTITY);
        let bone = app.world_mut().spawn((Name::new("head"), Transform::IDENTITY)).id();
        let mesh = app.world_mut().spawn(ViewVisibility::HIDDEN).id();
        let figure = app
            .world_mut()
            .spawn((
                FigureOf(drawing),
                ChildOf(drawing),
                Transform::IDENTITY,
                ModelLods::new(vec![(mesh, paragon_core::rendering::model_node::level_bit(2))]),
                LookAt::for_test(&[bone]),
            ))
            .id();
        app.world_mut().run_schedule(PostUpdate);
        assert_eq!(
            app.world().get::<ModelLods>(figure).unwrap().level(),
            2,
            "fixture must be at logical LOD 2 (0.2 s throttle gap)"
        );

        let mut elapsed_ms = 0u64;
        let mut step_ms = |app: &mut App, ms: u64| {
            elapsed_ms += ms;
            app.world_mut()
                .resource_mut::<WorldClock>()
                .advance(elapsed_ms as f64 / 1000.0);
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(ms));
            app.world_mut().run_schedule(ClientPass);
        };

        // Frame 1: initial listing wake-up frame (16 ms) hears the conversation target and rolls the
        // initial glance countdown in [1500, 3999] ms.
        step_ms(&mut app, 16);

        // Snapshot core look-at + RNG state right after the wake-up turn so we can compare exact full-dt
        // (0.24 s) vs clamped-dt (0.10 s) stepping.
        let look_before_throttle = app.world().get::<LookAt>(figure).unwrap().look.clone();
        let rng_after_wake = *app.world().resource::<Randoms>();
        let yaw_before = look_before_throttle.part(Which::Head).angles().0;

        // Frames 2..4 (3 × 60 ms = 180 ms < 200 ms LOD-2 gap): all three must be throttled.
        for _ in 0..3 {
            step_ms(&mut app, 60);
            assert!(
                app.world()
                    .get::<crate::creature::update_gate::UpdateGate>(drawing)
                    .is_some_and(|g| crate::creature::update_gate::UpdateGate::dt(Some(g), 0.06).is_none()),
                "LOD-2 creature must remain throttled below 0.2 s"
            );
            assert_eq!(
                app.world()
                    .get::<LookAt>(figure)
                    .unwrap()
                    .look
                    .part(Which::Head)
                    .angles()
                    .0,
                yaw_before,
                "throttled frames must not step head angle"
            );
        }

        // Frame 5 (4 × 60 ms = 240 ms >= 200 ms): throttle releases with gathered dt = 0.24 s.
        step_ms(&mut app, 60);
        let gathered_dt = crate::creature::update_gate::UpdateGate::dt(
            app.world().get::<crate::creature::update_gate::UpdateGate>(drawing),
            0.0,
        )
        .expect("LOD-2 creature must pass throttle at 0.24 s");
        assert!(
            (gathered_dt - 0.24).abs() < 1e-5,
            "expected gathered dt 0.24 s, got {gathered_dt}"
        );

        let actual_yaw = app
            .world()
            .get::<LookAt>(figure)
            .unwrap()
            .look
            .part(Which::Head)
            .angles()
            .0;

        let step_reference = |mut look: paragon_core::animation::looking::LookAt, mut rng: Randoms, dt: f32| {
            let placement = object_eye_placement(
                None,
                paragon_core::math::Vec3::ZERO,
                paragon_core::math::Vec3::new(0.0, 1.0, 0.0),
                Some(look.parts()),
                None,
            );
            let forward = look.place_eyes(&placement, false, false);
            let step = Look {
                object: Some(npc),
                dt,
                eye: placement.position,
                forward,
                dead: false,
                far: false,
                player: hero,
                track: None,
                cut_steps: &[],
            };
            let hero_eyes = paragon_core::math::Vec3::new(2.0, 2.0, 0.0);
            update_look_at_frame(&mut look, &step, &mut rng, |slots| {
                [None, slots[0].map(|_| hero_eyes), None, slots[2].map(|_| hero_eyes)]
            });
            (look, rng)
        };

        let (ref_full, ref_rng_after_one) = step_reference(look_before_throttle.clone(), rng_after_wake, gathered_dt);
        let (ref_clamped, _) = step_reference(look_before_throttle, rng_after_wake, 0.1);
        let full_yaw = ref_full.part(Which::Head).angles().0;
        let clamped_yaw = ref_clamped.part(Which::Head).angles().0;

        // 1. Part angle step: matches full `speed * 0.24`, strictly larger than clamped `speed * 0.10`.
        assert!(
            (actual_yaw - full_yaw).abs() < 1e-5,
            "head yaw must match unclamped 0.24 s step: got {actual_yaw}, expected {full_yaw} (clamped={clamped_yaw})"
        );
        assert!(
            actual_yaw.abs() > clamped_yaw.abs() * 1.5,
            "head yaw must advance by full >= 0.2 s step instead of 0.1 s clamp: actual={actual_yaw}, clamped={clamped_yaw}"
        );

        // 2. Glance countdown: replay the exact initial countdown drawn on Frame 1 (`Globals::shipped()`),
        //    then run throttled 0.24 s cycles until `glance.next` expires and rolls the next glance RNG.
        //    With the old 0.1 s clamp (100 ms per passing frame instead of 240 ms), the roll would not fire
        //    on this cycle.
        let mut initial_rng = Randoms::default();
        let globals = Globals::shipped();
        let _first_roll = initial_rng.random_below(100);
        let (least, most) = (globals.min_time as i32, globals.max_time as i32);
        let initial_countdown = initial_rng.random_below((most - least).max(0) as u32) as i32 + least;
        // Frame 5 already subtracted `step_countdown_ms` once; compute how many additional passing cycles reach <= 0,
        // plus one more passing cycle to trigger the roll (`if self.next >= 1 { self.next -= ms; return; }`).
        let step_countdown_ms = paragon_core::ai::ai_slice::ms_of(gathered_dt) as i32;
        assert_eq!(step_countdown_ms, 240);
        let mut remaining = initial_countdown - step_countdown_ms;
        let mut extra_passing_cycles = 0usize;
        while remaining >= 1 {
            remaining -= step_countdown_ms;
            extra_passing_cycles += 1;
        }
        // Verify that under a 0.1 s clamp (`100 ms` per passing cycle), `initial_countdown` would STILL be
        // strictly positive after `(1 + extra_passing_cycles)` passing cycles, so the test unambiguously
        // discriminates unclamped vs clamped glance cadence.
        assert!(
            initial_countdown - ((1 + extra_passing_cycles) as i32) * 100 >= 1,
            "initial countdown {initial_countdown} ms must exceed clamped budget over {} cycles",
            1 + extra_passing_cycles
        );
        assert_eq!(
            *app.world().resource::<Randoms>(),
            ref_rng_after_one,
            "no glance RNG roll yet after first 240 ms countdown decrement"
        );

        // Run the countdown cycles up to expiration (no RNG roll yet), then one more passing cycle that rolls.
        for _ in 0..extra_passing_cycles {
            for _ in 0..4 {
                step_ms(&mut app, 60);
            }
        }
        let rng_before_roll = *app.world().resource::<Randoms>();
        assert_eq!(
            rng_before_roll, ref_rng_after_one,
            "glance countdown reaches <= 0 on the final decrement cycle without rolling early"
        );

        for _ in 0..4 {
            step_ms(&mut app, 60);
        }
        let rng_after_roll = *app.world().resource::<Randoms>();
        assert_ne!(
            rng_after_roll, rng_before_roll,
            "next passing cycle after full 240 ms decrements must trigger the glance RNG roll"
        );
    }

    #[test]
    fn live_eye_pose_reads_current_transforms_before_propagation() {
        use bevy::ecs::system::RunSystemOnce;
        use std::f32::consts::FRAC_PI_2;

        let mut app = App::new();
        app.add_plugins(bevy::transform::TransformPlugin);
        let root = app
            .world_mut()
            .spawn((
                crate::world::level::LevelRoot,
                Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
            ))
            .id();
        let actor = app.world_mut().spawn((Transform::IDENTITY, ChildOf(root))).id();
        let head = app
            .world_mut()
            .spawn((Transform::from_xyz(0.0, 0.0, 1.5), ChildOf(actor)))
            .id();
        let eye_hook = app
            .world_mut()
            .spawn((CrustHook(5), Transform::from_xyz(0.0, 0.1, 0.2), ChildOf(head)))
            .id();

        // Propagate initial pose so `GlobalTransform` caches the old position.
        app.update();
        let stale_global = *app.world().get::<GlobalTransform>(eye_hook).unwrap();

        // Move the head bone without running propagation: `GlobalTransform` stays stale.
        app.world_mut().get_mut::<Transform>(head).unwrap().translation = Vec3::new(3.0, -2.0, 4.0);
        assert_eq!(*app.world().get::<GlobalTransform>(eye_hook).unwrap(), stale_global);

        let pose = app
            .world_mut()
            .run_system_once(move |hierarchy: FigureHierarchy| {
                let to_level = hierarchy.to_level();
                let mut raw = Vec::new();
                let mut hooks = Vec::new();
                hierarchy.live_eye_pose(
                    actor,
                    paragon_core::math::Quat::IDENTITY,
                    to_level,
                    &mut raw,
                    &mut hooks,
                )
            })
            .unwrap()
            .expect("eye hook pose resolved");
        assert_eq!(pose.hooks.len(), 1);
        assert_eq!(pose.hooks[0].0, 5);
        let expected = paragon_core::math::Vec3::new(3.0, -1.9, 4.2);
        assert!(
            pose.hooks[0].1.distance(expected) < 1e-4,
            "expected live hook position {expected:?}, got {:?}",
            pose.hooks[0].1
        );
    }
}
