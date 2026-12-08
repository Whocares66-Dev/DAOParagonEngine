//! A creature's death played, as ExecuteEffect's sub-action 51 (0x007AAC10) plays its death effect. The death
//! effect (paragon-core's effects.rs) puts it in `Deaths::dying`; here what it was doing is dropped and the effect's
//! animation (+0x34, `paragon_core::game::effects::death::death_shown`: anim_base's Die 250 for an ordinary death, a
//! deathblow's React) is played, then the loop it goes on to (the row's TransitionTo: Die's is Dead, 3) held; the death
//! is finished (EVENT_TYPE_DEATH on its script) when the animation's step ends, by `play_death`. An unsync death plays
//! `(anim, 1.0, 2.5, 0)`, its timer the clip's length (0x007AB1D4-0x007AB24C); a sync death (a deathblow's) goes
//! through 0x007A7290 to 0x007A4D50, which plays the React at blend 3.0 (its record's +0x24 is 1.0) and sets the timer
//! to the React's AnimationStepLength (read 2026-10-23). The exe's sub-action then plays Dead (3) held each tick
//! (DAOLib dev/COMBAT.md); that the creature enters it by its clip's TransitionTo once the clip ends is the registered
//! one below. With no clip the step's time is 0 and DEATH follows at the next tick. A creature raised again (its health
//! above 0 again: IsDead is derived from health) stands.
//!
//! A decaying corpse's fade (`fade_corpses`) is here too.

use super::install_data::InstallData;
use super::objects::Draws;
use super::performer::{BLEND, Performer, TRANSITION_BLEND, clips::load_row};
use super::{creature_clock, rules};
use crate::creature::clipset::{ClipSet, Next, PAUSE_ROW};
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use paragon_core::animation::{StepRows, animation_step_length, body_animation_loops};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::effects::death::{DeathNotice, DeathPlay, DeathRestart};
use paragon_core::game::performing::row_transition;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::timer::WorldClock;

/// A figure's mesh while its corpse fades (`fade_corpses`): its material made its own, and the pass's own state, which
/// the fade's end gives back (`MaterialStateOverride::End` 0x004F3200).
#[derive(Component)]
pub(crate) struct Fading(crate::render::state::Draw);

/// A decaying corpse's fade (decay.rs, the creature's alpha at +0x190, 1 to 0 over its last 2 s): drawn as the game's
/// mml_fOpacityMultiplier over its character materials, which blend while it is below 1 (the corpse is destroyed when
/// the fade ends, so nothing is put back). The character materials are the figure's own (level.rs makes one per part).
pub(super) fn fade_corpses(
    In(fades): In<Vec<(Entity, f32)>>,
    mut commands: Commands,
    children: Query<&Children>,
    mut meshes: Query<(&mut crate::render::render_path::PathMaterials, Option<&Fading>)>,
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
) {
    for (entity, alpha) in fades {
        for part in children.iter_descendants(entity) {
            if let Ok((mut materials, fading)) = meshes.get_mut(part) {
                fade_part(&mut commands, part, &mut materials, fading, alpha, &mut characters);
            }
        }
    }
}

/// [`fade_corpses`]'s reading of the rules: each decaying corpse's opacity, by its drawing.
pub(super) fn corpse_fades(
    creatures: Query<(Entity, &Draws)>,
    objects: Query<(&Object, &CreatureData, &ModelState)>,
) -> Vec<(Entity, f32)> {
    creatures
        .iter()
        .filter_map(|(entity, draws)| {
            let (_, creature, model) = objects.get(draws.0).ok()?;
            // ApplyFade multiplies the stored corpse fade by the object's alpha-effects scale.
            Some((entity, creature.decay.fade? * model.fade_scale))
        })
        .collect()
}

/// One mesh given the model's opacity `alpha` (`AnimBase::ApplyModelOpacity` 0x00A61280,
/// `render::material_fade::apply_model_opacity`): below 1 mml_fOpacityMultiplier on its character material is `alpha`,
/// blended; at 1 it is 1, under the pass's own state. The first fade makes the material its own (`Fading`), as a model
/// drawn at run time (an arrow, arrows.rs) shares its materials with those drawn with it.
pub(crate) fn fade_part(
    commands: &mut Commands,
    part: Entity,
    materials: &mut crate::render::render_path::PathMaterials,
    fading: Option<&Fading>,
    alpha: f32,
    characters: &mut Assets<crate::render::material::DaoCharacter>,
) {
    use crate::render::material_fade::{ENDED_MULTIPLIER, faded_state};
    use crate::render::render_path::Vanilla;
    use paragon_core::rendering::material_instance::{ModelOpacity, apply_model_opacity};
    let own = if let Some(fading) = fading {
        fading.0
    } else {
        let Vanilla::Character(handle) = &materials.vanilla else {
            return;
        };
        let Some(own) = characters.get(handle).cloned() else {
            return;
        };
        let state = own.state;
        materials.vanilla = Vanilla::Character(characters.add(own));
        commands.entity(part).insert(Fading(state));
        state
    };
    if let Vanilla::Character(handle) = &materials.vanilla
        && let Some(mut m) = characters.get_mut(handle)
    {
        (m.params.misc.x, m.state) = match apply_model_opacity(alpha) {
            // At exactly 0 (the fade's end) the passes are not drawn (`MaterialObjectInstance::Render` 0x004F5840).
            ModelOpacity::Faded(alpha) => (
                alpha,
                faded_state(own, Some(alpha), crate::render::state::FadeMode::Model),
            ),
            ModelOpacity::Ended => (ENDED_MULTIPLIER, own),
        };
    }
}

use paragon_core::game::performing::{DEAD, DIE};

/// A creature whose death is being played or played out. The death's clip hands to the loop it goes on to by the clip
/// set's Done rule (`ClipSet::then`, 0x00696C50).
#[derive(Component)]
pub(crate) struct Dying;

/// The animation event that turns the controller off (`CCCreature::OnAnimationEvent` 0x006C0BF0, case 0x23, dispatched
/// by the JMP at 0x006C0C3E, handler 0x006C0CC6).
const CONTROLLER_OFF_EVENT: u32 = 0x23;

/// The time at which a death clip's animation event 0x23 turns its creature's controller off
/// (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 0x23, `paragon_core::ai::movement::disable_controller_collision`),
/// on the world's creature clock.
#[derive(Component, Clone, Copy)]
pub(crate) struct ControllerOffAt(pub f32);

/// The death clips' event 0x23 reached: the creature's controller is turned off (0x006A0DF0), and it is placed plainly
/// from then.
pub(super) fn controller_off(
    clock: Option<Res<WorldClock>>,
    mut commands: Commands,
    creatures: Query<(Entity, &Draws, &ControllerOffAt)>,
    mut objects: Query<(&Object, &mut CreatureData, Option<&mut Place>)>,
) {
    let Some(clock) = clock else {
        return;
    };
    let now = clock.now as f32;
    for (entity, draws, at) in &creatures {
        if now >= at.0 {
            // DisableControllerCollision: no clip, manual placement and no controller interaction.
            if let Ok((_, mut creature, place)) = objects.get_mut(draws.0) {
                creature.root_motion.run_without_clip();
                if let Some(mut place) = place {
                    place.placement.manual = true;
                }
                creature.controller.interaction_count = 0;
                creature.controller.included = Some(false);
            }
            commands.entity(entity).remove::<ControllerOffAt>();
        }
    }
}

/// A drawing whose creature's death hook was told ([`DeathNotice`]), for [`death_hooks`].
#[derive(Component)]
pub(super) struct DeathNoticed;

/// A drawing whose creature's death began its step again ([`DeathRestart`]), for [`die`].
#[derive(Component)]
pub(super) struct DeathRestarted;

/// A creature's death hook told ([`DeathNotice`], `SEffectsHolder_OnDeath` 0x006B3620): its drawings marked for
/// [`death_hooks`], which carries out the host's part where the frame took the rules' notices.
pub(super) fn death_noticed(
    notice: On<DeathNotice>,
    objects: Query<&super::objects::Drawings>,
    mut commands: Commands,
) {
    let Ok(drawings) = objects.get(notice.entity) else {
        return;
    };
    for drawing in drawings.iter() {
        commands.entity(drawing).try_insert(DeathNoticed);
    }
}

/// A dying creature's ExecuteEffect begun again told ([`DeathRestart`], core's `death_command_started`): its drawings
/// marked for [`die`], which plays the step's first tick again.
pub(super) fn death_restarted(
    restart: On<DeathRestart>,
    objects: Query<&super::objects::Drawings>,
    mut commands: Commands,
) {
    let Ok(drawings) = objects.get(restart.entity) else {
        return;
    };
    for drawing in drawings.iter() {
        commands.entity(drawing).try_insert(DeathRestarted);
    }
}

/// The death hooks the script world asked the host for. A death with no SimulateDeath held (the health handler) or a
/// SimulateDeath applied to a creature with no death on top (a [`DeathNotice`] told, 0x007A0E30, marked by
/// [`death_noticed`]) runs the holder's slot 0x78, `SEffectsHolder_OnDeath` 0x006B3620: its look-at back to
/// neutral and its movement controller hard-stopped (`MovementController::HardStop` 0x00A63AF0, [`hard_stop`]); its
/// `LiftObstacle` and `RefreshTriggerMembership` are not done here (the stamps and triggers follow a creature's life
/// and position, not this event: a playing-dead creature keeps its stamp, which the exe's hook lifts: left to the
/// movement side).
///
/// A creature's DEATH with a decay behaviour other than 2 (`DestroyPhysicsController`, core's `PhysicsReleased` told)
/// has no observer here: the creature's collision body is its walker's, which the other walkers take as an obstacle and
/// which lives in walk.rs's controller (a corpse is dropped as an obstacle there by `creature_dead`, not by this
/// release). A change that makes the release exact is inside that controller.
pub(super) fn death_hooks(
    mut commands: Commands,
    marked: Query<Entity, With<DeathNoticed>>,
    mut creatures: Query<
        (Entity, &mut crate::world::level::Walker),
        (With<DeathNoticed>, With<Draws>, With<Performer>),
    >,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
) {
    // Every mark taken, whether or not its drawing is a walking creature's, as the notices were.
    for entity in &marked {
        commands.entity(entity).remove::<DeathNoticed>();
    }
    for (entity, mut walker) in &mut creatures {
        super::performer::stops::hard_stop(&mut commands, entity, &mut walker);
        for (of, mut look) in &mut figures {
            if of.0 == entity {
                look.neutral();
            }
        }
    }
}

/// What a death's playing reads and writes of the app ([`die`]).
#[derive(SystemParam)]
pub(super) struct DeathBodies<'w, 's> {
    restarted: Query<'w, 's, (Entity, &'static Draws), With<DeathRestarted>>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
    commands: Commands<'w, 's>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            Option<&'static Dying>,
            &'static Transform,
            Option<(
                &'static AnimationGraphHandle,
                &'static crate::world::level::ClipRest,
                &'static crate::world::level::ClipTree,
            )>,
        ),
    >,
    ids: Query<'w, 's, &'static ObjectId>,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
}

/// Exclusive: each creature's death is decided by the rules over the whole world (core's `death_step`, the sync death's
/// record, `play_death`) between its body's reads and writes, the rules' part of each creature made where its reads are
/// in, in the order of the creatures and of the rules' calls within each.
pub(super) fn die(world: &mut World, bodies: &mut SystemState<DeathBodies>) {
    if !rules::has_rules(world) {
        return;
    }
    let Some(install) = crate::world::level::Install::of(world) else {
        return;
    };
    let now = creature_clock(rules::rules(world));
    let data = InstallData::new(&install, None);
    // The deaths whose ExecuteEffect began again after a clear (core `death_command_started`, marked by
    // [`death_restarted`]): its first tick is played again. Taken at the start of every run, nearly always none.
    let (restarted, list): (Vec<(Entity, Option<u32>)>, Vec<(Entity, u32, bool)>) = match bodies.get_mut(world) {
        Ok(b) => (
            b.restarted
                .iter()
                .map(|(entity, draws)| (entity, b.ids.get(draws.0).ok().map(|id| id.0)))
                .collect(),
            b.creatures
                .iter()
                .filter_map(|(entity, draws, _, _, _, _, dying, ..)| {
                    Some((entity, b.ids.get(draws.0).ok()?.0, dying.is_some()))
                })
                .collect(),
        ),
        Err(_) => return,
    };
    for &(entity, _) in &restarted {
        world.entity_mut(entity).remove::<DeathRestarted>();
    }
    let restarted: Vec<u32> = restarted.into_iter().filter_map(|(_, object)| object).collect();
    for (entity, object, dying) in list {
        let dead = rules::rules(world).creature_dead(object);
        match (dying, dead) {
            (false, false) => {}
            (true, false) => {
                let Ok(DeathBodies {
                    mut commands,
                    mut creatures,
                    mut rows,
                    ..
                }) = bodies.get_mut(world)
                else {
                    continue;
                };
                let Ok((_, _, performer, mut player, mut transitions, ..)) = creatures.get_mut(entity) else {
                    continue;
                };
                commands.entity(entity).remove::<Dying>();
                let pause = performer.pause;
                if let Some(mut recorded) = rows.of_mut(entity) {
                    transitions
                        .play(&mut recorded, &mut player, PAUSE_ROW, pause, BLEND)
                        .repeat();
                }
            }
            // The death's clip played out: the clip set's Done rule hands it to the loop.
            // Each later tick of the death (core `execute_effect_holds_dead`, 0x007AB33D..0x007AB3B8): Dead played
            // looping at the blend code -2.0, a fifth of its own length (a looping row's step, 0x006957A0), where the
            // rule asks. A looping Dead asked for again is not started again (the clip set's play).
            (true, true) if !restarted.contains(&object) => {
                let Some(playing) = bodies.get_mut(world).ok().and_then(|b| {
                    b.creatures
                        .get(entity)
                        .ok()
                        .and(b.rows.of(entity))
                        .map(paragon_core::animation::playing::PlayingRows::current)
                }) else {
                    continue;
                };
                if !paragon_core::game::effects::death::execute_effect_holds_dead(
                    rules::rules_mut(world),
                    &data,
                    object,
                    playing,
                ) {
                    continue;
                }
                let Ok(DeathBodies {
                    mut graphs,
                    mut clip_assets,
                    mut creatures,
                    mut rows,
                    ..
                }) = bodies.get_mut(world)
                else {
                    continue;
                };
                let Ok((_, _, mut performer, mut player, mut transitions, _, _, _, figure)) = creatures.get_mut(entity)
                else {
                    continue;
                };
                let clip = match figure {
                    Some((graph, rest, tree)) => load_row(
                        &install,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        DEAD,
                    ),
                    None => performer.clips.get(&DEAD).copied(),
                };
                if let Some((dead, length)) = clip
                    && let Some(mut recorded) = rows.of_mut(entity)
                {
                    let ms = paragon_core::game::performing::blend_length(
                        (length * 1000.0) as i32,
                        paragon_core::game::performing::BLEND_CODE_FIFTH,
                    );
                    let blend = std::time::Duration::from_millis(u64::try_from(ms).unwrap_or(0));
                    // slot 0xB0 at 0x007AB388, 0x007AB3B8
                    transitions.play(&mut recorded, &mut player, DEAD, dead, blend).repeat();
                }
            }
            (_, true) => {
                // A death in a start clip must not become a stop clip over the corpse: the creature's death notice
                // hard-stops its movement controller (`SEffectsHolder_OnDeath` 0x006B3620 calls
                // `MovementController::HardStop` 0x00A63AF0, state 0 at once).
                let current = {
                    let Ok(DeathBodies {
                        mut commands,
                        mut creatures,
                        rows,
                        ..
                    }) = bodies.get_mut(world)
                    else {
                        continue;
                    };
                    let Ok((_, _, _, _, _, mut walker, ..)) = creatures.get_mut(entity) else {
                        continue;
                    };
                    super::performer::stops::hard_stop(&mut commands, entity, &mut walker);
                    match rows.of(entity) {
                        Some(recorded) => recorded.current(),
                        None => continue,
                    }
                };
                // Sub-action 51's first tick (`paragon_core::game::effects::death::death_step`): the death's row
                // through SkipToStateLoop from the creature's current row, and how it plays; a creature dead with no
                // death effect (its health set to 0 alone) plays Die.
                let (row, play) =
                    paragon_core::game::effects::death::death_step(rules::rules_mut(world), &data, object, current)
                        .unwrap_or((DIE, DeathPlay::Once));
                let sync = play == DeathPlay::Sync;
                let killer = paragon_core::game::effects::death::killer_rows(rules::rules(world), object);
                // A sync death is placed by its partner (`PlayEffectOneShotPlaced` 0x007A7290: `SyncEffectPlacement`
                // 0x007A6DA0 fills the record, `PlayClipTimed` 0x007A4D50 plays the clip with it through
                // `ApplyAnimationPlacement` 0x007A3370): the killer's grab puts the victim where the ability's sync row
                // says, and the clip's share of the lerp decides its blend (3.0 from 0.01, else -1.0, 0x007A4D83), as
                // for any placed clip. (`ExecuteEffect` calls `PlayEffectOneShotPlaced` at 0x007AB1C7, which calls
                // `SyncEffectPlacement` at 0x007A72CE and `PlayClipTimed` at 0x007A72E8, which calls
                // `ApplyAnimationPlacement` at 0x007A4D6D.)
                if sync {
                    // The holder bound to its partner (0x007AB181-0x007AB186) and the record's side of the placement
                    // (0x007A6DA0).
                    paragon_core::game::sync::sync_death_shown(rules::rules_mut(world), &data, object); // CALL 0x007A7290 at 0x007AB1C7
                }
                let placed = sync
                    .then(|| paragon_core::game::effects::death::death_placement(rules::rules(world), &data, object)) // 0x007AB1C7
                    .flatten();
                // The death's step time the rules are given (`play_death`), once the body's plays are made.
                let told = {
                    let Ok(DeathBodies {
                        mut graphs,
                        mut clip_assets,
                        mut commands,
                        mut creatures,
                        mut rows,
                        ..
                    }) = bodies.get_mut(world)
                    else {
                        continue;
                    };
                    let Ok((_, _, mut performer, mut player, mut transitions, walker, _, place, figure)) =
                        creatures.get_mut(entity)
                    else {
                        continue;
                    };
                    let Some(mut recorded) = rows.of_mut(entity) else {
                        continue;
                    };
                    let pause = performer.pause;
                    // Whether a row loops is the body's (`CCObject::IsAnimationLooping` 0x00695390: its trees before
                    // the table), as `AnimationStepLength` (0x006957A0) and Done (0x00696C50) ask it.
                    let trees = recorded.trees().clone();
                    let mut clip_of = |performer: &mut Performer, row: i32| match figure {
                        Some((graph, rest, tree)) => load_row(
                            &install,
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
                    let lengths = paragon_core::game::performing::death_chain_lengths(&data, shown, |r| {
                        clip_of(&mut performer, r).map(|c| c.1)
                    });
                    let row_event_ms = |id: u32| {
                        figure.and_then(|(_, _, tree)| {
                            super::performer::clips::row_file(&install, *tree, &performer, shown)
                                .and_then(|(file, _)| super::performer::clips::clip_event_ms(&install, &file, id))
                        })
                    };
                    let step_ms = animation_step_length(
                        &StepRows {
                            length_ms: &|r| lengths.get(&r).copied().unwrap_or(0),
                            has_node: &|r| lengths.contains_key(&r),
                            loops: &|r| body_animation_loops(&data, Some(&trees), r),
                            transition_to: &|r| row_transition(&data, r),
                            event_ms: &|r, id| if r == shown { row_event_ms(id as u32) } else { None },
                            killer,
                        },
                        shown,
                    );
                    let controller_off_ms = (play != DeathPlay::Held && clip.is_some())
                        .then(|| row_event_ms(CONTROLLER_OFF_EVENT))
                        .flatten();
                    let step_seconds =
                        std::time::Duration::from_millis(u64::try_from(step_ms).unwrap_or(0)).as_secs_f32();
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
                        DeathPlay::Sync => match placed {
                            Some(p) if !paragon_core::game::sync::placed_clip_fades(&p) => std::time::Duration::ZERO, // 0x007A4D83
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
                            |r| paragon_core::game::performing::death_transition(&data, r),
                            |r| body_animation_loops(&data, Some(&trees), r),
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
                        commands.queue(super::performer::effects::start_motion(
                            entity,
                            &install,
                            tree,
                            &performer,
                            shown,
                            length,
                            place.translation,
                            walker.orientation,
                            placed,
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
                paragon_core::game::effects::death::play_death(rules::rules_mut(world), object, told);
            }
        }
    }
    bodies.apply(world);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::{DaoCharacter, DaoCharacterParams};
    use crate::render::material_fade::ENDED_MULTIPLIER;
    use crate::render::render_path::{PathMaterials, Vanilla};
    use crate::render::state::{Draw, FadeMode};
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::rendering::material_instance::MODEL_OPACITY_FLOOR;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Assets<DaoCharacter>>();
        world
    }

    /// A character material whose own mml_fOpacityMultiplier is `opacity`.
    fn material(world: &mut World, opacity: f32) -> Handle<DaoCharacter> {
        world.resource_mut::<Assets<DaoCharacter>>().add(DaoCharacter {
            params: DaoCharacterParams {
                misc: Vec4::new(opacity, 1.0, 0.0, 0.0),
                ..default()
            },
            decal: default(),
            tint_mask: default(),
            normal_map: default(),
            specular_mask: default(),
            noise: default(),
            reflection: default(),
            emissive: default(),
            emotions_mask0: default(),
            emotions_mask1: default(),
            emotions_normal: default(),
            age_normal: default(),
            brow_stubble: default(),
            brow_stubble_normal: default(),
            gore: default(),
            remote_decal: default(),
            state: Draw::opaque(),
            order: 0.0,
            after_opaque: false,
        })
    }

    fn part(world: &mut World, vanilla: Vanilla) -> Entity {
        world
            .spawn(PathMaterials {
                vanilla,
                instance: None,
            })
            .id()
    }

    fn fade(world: &mut World, part: Entity, alpha: f32) {
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: Query<(&mut PathMaterials, Option<&Fading>)>,
                      mut characters: ResMut<Assets<DaoCharacter>>| {
                    let (mut materials, fading) = meshes.get_mut(part).unwrap();
                    fade_part(&mut commands, part, &mut materials, fading, alpha, &mut characters);
                },
            )
            .unwrap();
    }

    fn handle(world: &World, part: Entity) -> Handle<DaoCharacter> {
        match &world.get::<PathMaterials>(part).unwrap().vanilla {
            Vanilla::Character(h) => h.clone(),
            _ => panic!("a character mesh"),
        }
    }

    /// The multiplier and the state the part is drawn with.
    fn drawn(world: &World, part: Entity) -> (f32, Draw) {
        let m = world
            .resource::<Assets<DaoCharacter>>()
            .get(&handle(world, part))
            .unwrap();
        (m.params.misc.x, m.state)
    }

    /// `ApplyModelOpacity` 0x00A61280 below 1: the multiplier is the opacity itself (0x004F43C0), not times the
    /// material's own, blended under mode 4; the material shared with others is untouched.
    #[test]
    fn a_corpse_part_below_one_is_drawn_at_the_opacity_blended() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let part = part(&mut world, Vanilla::Character(material.clone()));
        fade(&mut world, part, 0.25);
        assert_eq!(drawn(&world, part), (0.25, Draw::opaque().faded(FadeMode::Model)));
        assert_eq!(
            world
                .resource::<Assets<DaoCharacter>>()
                .get(&material)
                .unwrap()
                .params
                .misc
                .x,
            0.5
        );
    }

    /// Below 0 is 0 (0x00A612D3-0x00A612E0), and a faded instance at exactly 0 draws none of its passes
    /// (`MaterialObjectInstance::Render` 0x004F5840, 0x004F58DD to 0x004F58EA): neither colour nor depth is written, at
    /// the fade's own 0 as well. Just above 0 the part is drawn, blended under mode 4.
    #[test]
    fn a_corpse_part_at_zero_or_below_draws_nothing() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = part(&mut world, Vanilla::Character(material));
        for alpha in [-1.0, 0.0] {
            fade(&mut world, part, alpha);
            let (opacity, state) = drawn(&world, part);
            assert_eq!(opacity, MODEL_OPACITY_FLOOR);
            assert_eq!(state, Draw::opaque().faded(FadeMode::Model).skipped());
            assert!(!state.depth_write && state.color_write_mask == 0);
        }
        fade(&mut world, part, 0.01);
        assert_eq!(drawn(&world, part), (0.01, Draw::opaque().faded(FadeMode::Model)));
    }

    /// 1 or more ends it (End 0x004F3200): multiplier 1 and the pass's own state, unblended, whether faded before or
    /// not.
    #[test]
    fn a_corpse_part_at_one_is_drawn_unblended_at_one() {
        let mut world = world();
        let material = material(&mut world, 0.5);
        let at_once = part(&mut world, Vanilla::Character(material.clone()));
        fade(&mut world, at_once, 1.0);
        assert_eq!(drawn(&world, at_once), (ENDED_MULTIPLIER, Draw::opaque()));
        let after = part(&mut world, Vanilla::Character(material));
        fade(&mut world, after, 0.5);
        fade(&mut world, after, 1.0);
        assert_eq!(drawn(&world, after), (ENDED_MULTIPLIER, Draw::opaque()));
        fade(&mut world, after, 0.25);
        assert_eq!(drawn(&world, after), (0.25, Draw::opaque().faded(FadeMode::Model)));
    }

    /// A NaN ends the fade (the unordered FCOMP at 0x00A61346).
    #[test]
    fn a_corpse_part_given_nan_is_drawn_unblended_at_one() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let part = part(&mut world, Vanilla::Character(material));
        fade(&mut world, part, 0.5);
        fade(&mut world, part, f32::NAN);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
    }

    /// Every part of the model at the same opacity (0x00A61371-0x00A6143A), each on its own copy of a shared material.
    #[test]
    fn every_part_of_a_corpse_is_given_the_same_opacity_on_its_own_material() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let parts = [
            part(&mut world, Vanilla::Character(material.clone())),
            part(&mut world, Vanilla::Character(material.clone())),
        ];
        for p in parts {
            fade(&mut world, p, 0.25);
        }
        for p in parts {
            assert_eq!(drawn(&world, p).0, 0.25);
            assert_ne!(handle(&world, p), material);
        }
        assert_ne!(handle(&world, parts[0]), handle(&world, parts[1]));
    }

    /// No model, nothing done (0x00A612C1): a part with no character material is left as it is.
    #[test]
    fn a_part_with_no_model_material_is_left_alone() {
        let mut world = world();
        let part = part(&mut world, Vanilla::Character(Handle::default()));
        fade(&mut world, part, 0.25);
        assert_eq!(handle(&world, part), Handle::default());
        assert!(world.get::<Fading>(part).is_none());
    }
}

#[cfg(test)]
mod controller_off_tests {
    use super::{ControllerOffAt, controller_off};
    use crate::scripting::{objects::spawn_drawing, rules};
    use bevy::prelude::*;
    use paragon_core::world::state::object::ObjectType;

    /// The animation event must wait for its timestamp, then make the same controller and placement changes as core.
    #[test]
    fn the_controller_off_event_waits_until_due_and_matches_the_rule() {
        let mut made = paragon_core::world::World::default();
        let area = made.place(made.hero()).unwrap().area;
        let creature = made.add(ObjectType::Creature, "dying", "", area, Default::default());
        let reference = made.add(ObjectType::Creature, "reference", "", area, Default::default());
        for id in [creature, reference] {
            let c = made.creature_mut(id).unwrap();
            c.controller.interaction_count = 7;
            c.controller.included = Some(true);
        }
        paragon_core::ai::movement::disable_controller_collision(&mut made, reference);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        app.add_systems(Update, controller_off);
        let drawing = spawn_drawing(app.world_mut(), creature, ControllerOffAt(2.0));
        app.update();
        assert!(app.world().get::<ControllerOffAt>(drawing).is_some());
        assert_eq!(
            rules::rules(app.world())
                .creature(creature)
                .unwrap()
                .controller
                .interaction_count,
            7
        );
        rules::rules_mut(app.world_mut()).clock_mut().now = 2.0;
        app.update();
        assert!(app.world().get::<ControllerOffAt>(drawing).is_none());
        let w = rules::rules(app.world());
        let actual = w.creature(creature).unwrap();
        let expected = w.creature(reference).unwrap();
        assert_eq!(actual.root_motion.is_lunging(), expected.root_motion.is_lunging());
        assert_eq!(
            actual.controller.interaction_count,
            expected.controller.interaction_count
        );
        assert_eq!(actual.controller.included, expected.controller.included);
        assert_eq!(
            w.place(creature).unwrap().placement.manual,
            w.place(reference).unwrap().placement.manual
        );
    }
}
