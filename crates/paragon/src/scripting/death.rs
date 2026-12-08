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
use super::rules;
use crate::creature::clipset::{ClipSet, Next, PAUSE_ROW};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::animation::sync_align::SyncAlign;
use paragon_core::animation::{StateRows, StepRows, animation_step_length, body_animation_loops};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::effects::animation::object_animation_loops;
use paragon_core::game::effects::death::{self, DeathNotice, DeathPlay, DeathRestart};
use paragon_core::game::performing::row_transition;
use paragon_core::game::sync;
use paragon_core::world::game::Data;
use paragon_core::world::state::death_effect::Deaths;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::timer::WorldClock;
use std::sync::Arc;

/// A figure's mesh while its corpse fades (`fade_corpses`): its material made its own, and the pass's own state, which
/// the fade's end gives back (`MaterialStateOverride::End` 0x004F3200).
#[derive(Component)]
pub(crate) struct Fading(crate::render::state::Draw);

/// A decaying corpse's fade (decay.rs, the creature's alpha at +0x190, 1 to 0 over its last 2 s): drawn as the game's
/// mml_fOpacityMultiplier over its character materials, which blend while it is below 1 (the corpse is destroyed when
/// the fade ends, so nothing is put back). The character materials are the figure's own (level.rs makes one per part).
pub(super) fn fade_corpses(
    In(fades): In<Arc<Vec<(Entity, f32)>>>,
    mut commands: Commands,
    children: Query<&Children>,
    mut meshes: Query<(&mut crate::render::render_path::PathMaterials, Option<&Fading>)>,
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
) {
    for &(entity, alpha) in fades.iter() {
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
    mut fades: Local<Arc<Vec<(Entity, f32)>>>,
) -> Arc<Vec<(Entity, f32)>> {
    // The pipe consumes its share before the next run, so the collection keeps its capacity.
    let buffer = Arc::make_mut(&mut fades);
    buffer.clear();
    buffer.extend(creatures.iter().filter_map(|(entity, draws)| {
        let (_, creature, model) = objects.get(draws.0).ok()?;
        // ApplyFade multiplies the stored corpse fade by the object's alpha-effects scale.
        Some((entity, creature.decay.fade? * model.fade_scale))
    }));
    Arc::clone(&fades)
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
    deaths: Option<ResMut<'w, Deaths>>,
    effects: Query<'w, 's, &'static mut Effects>,
    alignment: Query<'w, 's, &'static mut SyncAlign>,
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

#[derive(Default)]
pub(super) struct DeathScratch {
    restarted: Vec<u32>,
    drawings: Vec<(Entity, u32, bool)>,
}

/// Plays the death step in drawing order. Core's read-only rules observe each preceding play before the next one.
pub(super) fn die(
    install: Option<Res<crate::world::level::Install>>,
    clock: Option<Res<WorldClock>>,
    mut commands: Commands,
    mut access: ParamSet<(&World, DeathBodies)>,
    mut scratch: Local<DeathScratch>,
) {
    let (Some(install), Some(clock)) = (install, clock) else {
        return;
    };
    if !rules::has_rules(access.p0()) {
        return;
    }
    let now = clock.now as f32;
    let data = InstallData::new(&install.0, None);
    let DeathScratch { restarted, drawings } = &mut *scratch;
    restarted.clear();
    drawings.clear();
    let bodies = access.p1();
    // A restarted ExecuteEffect plays its first tick again on every drawing of that object.
    for (entity, draws) in &bodies.restarted {
        if let Ok(id) = bodies.ids.get(draws.0) {
            restarted.push(id.0);
        }
        commands.entity(entity).remove::<DeathRestarted>();
    }
    drawings.extend(
        bodies
            .creatures
            .iter()
            .filter_map(|(entity, draws, _, _, _, _, dying, ..)| {
                Some((entity, bodies.ids.get(draws.0).ok()?.0, dying.is_some()))
            }),
    );
    for &(entity, object, dying) in drawings.iter() {
        let dead = rules::rules(access.p0()).creature_dead(object);
        match (dying, dead) {
            (false, false) => {}
            (true, false) => {
                let mut bodies = access.p1();
                let Ok((_, _, performer, mut player, mut transitions, ..)) = bodies.creatures.get_mut(entity) else {
                    continue;
                };
                commands.entity(entity).remove::<Dying>();
                let pause = performer.pause;
                if let Some(mut recorded) = bodies.rows.of_mut(entity) {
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
                let Some(playing) = access.p1().rows.of(entity).map(PlayingRows::current) else {
                    continue;
                };
                if !death::execute_effect_holds_dead(rules::rules(access.p0()), &data, object, playing) {
                    continue;
                }
                let DeathBodies {
                    mut graphs,
                    mut clip_assets,
                    mut creatures,
                    mut rows,
                    ..
                } = access.p1();
                let Ok((_, _, mut performer, mut player, mut transitions, _, _, _, figure)) = creatures.get_mut(entity)
                else {
                    continue;
                };
                let clip = match figure {
                    Some((graph, rest, tree)) => load_row(
                        &install.0,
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
                    let DeathBodies {
                        mut creatures, rows, ..
                    } = access.p1();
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
                let world = rules::rules(access.p0());
                let (row, play) = death_step(world, &data, object, current).unwrap_or((DIE, DeathPlay::Once));
                let holder = world.entity_of(object);
                let killer = death::killer_rows(world, object);
                let sync = play == DeathPlay::Sync;
                let placement = sync.then(|| death::death_placement(world, &data, object)).flatten();
                if sync
                    && let Some(holder) = holder
                    && let Some(update) = sync_death_record(world, &data, object)
                {
                    if let Ok(mut alignment) = access.p1().alignment.get_mut(holder) {
                        update.apply(&mut alignment);
                    } else {
                        // The first bind creates the component. Apply any later bind to the same record.
                        commands
                            .entity(holder)
                            .entry::<SyncAlign>()
                            .or_insert_with(move || SyncAlign::new(object))
                            .and_modify(move |mut alignment| update.apply(&mut alignment));
                    }
                }
                if play == DeathPlay::Held
                    && let Some(holder) = holder
                    && let Ok(mut effects) = access.p1().effects.get_mut(holder)
                    && let Some(effect) = effects.valid_mut().find(|effect| effect.kind == DEATH_EFFECT)
                {
                    effect.engine.set_flag(DEATH_HELD_FLAG, 0);
                }
                // The death's step time the rules are given (`play_death`), once the body's plays are made.
                let told = {
                    let DeathBodies {
                        mut graphs,
                        mut clip_assets,
                        mut creatures,
                        mut rows,
                        ..
                    } = access.p1();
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
                            &install.0,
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
                    let mut at = shown;
                    let lengths: [_; 6] = std::array::from_fn(|_| {
                        let entry = (at, clip_of(&mut performer, at).map(|clip| (clip.1 * 1000.0) as i32));
                        at = row_transition(&data, at);
                        entry
                    });
                    let length_ms = |row| {
                        lengths
                            .iter()
                            .rev()
                            .find_map(|&(r, ms)| (r == row).then_some(ms).flatten())
                    };
                    let row_event_ms = |id: u32| {
                        figure.and_then(|(_, _, tree)| {
                            super::performer::clips::row_file(&install.0, *tree, &performer, shown)
                                .and_then(|(file, _)| super::performer::clips::clip_event_ms(&install.0, &file, id))
                        })
                    };
                    let step_ms = animation_step_length(
                        &StepRows {
                            length_ms: &|r| length_ms(r).unwrap_or(0),
                            has_node: &|r| length_ms(r).is_some(),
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
                        DeathPlay::Sync => match placement {
                            Some(p) if !sync::placed_clip_fades(&p) => std::time::Duration::ZERO, // 0x007A4D83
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
                            &install.0,
                            tree,
                            &performer,
                            shown,
                            length,
                            place.translation,
                            walker.orientation,
                            placement,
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
                if let Some(mut deaths) = access.p1().deaths
                    && let Some(death) = deaths.dying.iter_mut().find(|death| death.creature == object)
                {
                    death.due = Some(clock.now + f64::from(told));
                }
            }
        }
    }
}

/// Type 7's engine flag 0 is consumed by the first tick that holds its animation.
const DEATH_EFFECT: i32 = 7;
const DEATH_HELD_FLAG: usize = 0;
/// The death effect's script integer 0 is a positive row for the engine's IsSync test.
const DEATH_ROW: usize = 0;
const SHORT_BLEND_APPEARANCE: i32 = 0x4E29;

struct SyncDeathRecord {
    bound: Option<u32>,
    dwarf_offset: Option<(bool, Option<f32>)>,
}

impl SyncDeathRecord {
    fn apply(self, alignment: &mut SyncAlign) {
        if let Some(partner) = self.bound {
            alignment.bound = Some(partner);
        }
        if let Some((is_dwarf, offset)) = self.dwarf_offset {
            if let Some(record) = alignment.record_mut_if_made() {
                record.dwarf_offset = 1.0;
            }
            alignment.set_dwarf_offset_from_table(is_dwarf, offset);
        }
    }
}

/// The binding and dwarf offset that core's sync_death_shown writes before the placed clip starts.
fn sync_death_record(world: &paragon_core::world::World, data: &dyn Data, object: u32) -> Option<SyncDeathRecord> {
    use paragon_core::game::combat::deathblow::{COLUMN_DWARF_OFFSET, DWARF_APPEARANCE};
    let effect = world
        .effects(object)?
        .valid()
        .find(|effect| effect.kind == DEATH_EFFECT)?;
    let partner = paragon_core::game::effects::sync_pair::partner(object, effect);
    let bound = (effect.script.ints().get(DEATH_ROW).copied().unwrap_or(0) > 0).then_some(partner);
    let dwarf_offset = (effect.creator == object && !sync::dont_interpolate(effect)).then(|| {
        let is_dwarf = world.get(partner).is_some_and(|o| o.kind == ObjectType::Creature)
            && world
                .model_state(partner)
                .is_some_and(|model| model.appearance == DWARF_APPEARANCE);
        let offset = data.m2da_float(sync::TABLE_SYNC_ABILITIES, COLUMN_DWARF_OFFSET, effect.ability, "");
        (is_dwarf, offset)
    });
    (bound.is_some() || dwarf_offset.is_some()).then_some(SyncDeathRecord { bound, dwarf_offset })
}

/// Read the first tick of ExecuteEffect. The system clears the held flag through its Effects query.
fn death_step(
    world: &paragon_core::world::World,
    data: &dyn Data,
    object: u32,
    current: i32,
) -> Option<(i32, DeathPlay)> {
    let effect = world
        .effects(object)?
        .valid()
        .find(|effect| effect.kind == DEATH_EFFECT)?;
    let (animation, sync) = death::death_shown(world, object)?;
    let held = effect.engine.is_flag_set(DEATH_HELD_FLAG);
    let loops = |row| object_animation_loops(world, data, object, row);
    let state = |row| paragon_core::animation::rows::get_anim_state(data, row);
    let flags = paragon_core::game::effects::queries::effects_flags(world, Some(data), object);
    // IsSync for a death effect uses script int 0. The placement branch uses death_shown's sync flag.
    let row = if effect.script.ints().get(DEATH_ROW).copied().unwrap_or(0) <= 0
        && flags & 5 != 0
        && state(current) == paragon_core::animation::rows::STATE_LYING
    {
        DEAD
    } else if held {
        animation
    } else {
        let rows = StateRows {
            state: &state,
            loops: &loops,
            transition_to: &|row| row_transition(data, row),
        };
        paragon_core::animation::skip_to_state_loop(&rows, current, animation)
    };
    let play = if loops(row) {
        DeathPlay::Loop
    } else if held {
        DeathPlay::Held
    } else if sync {
        DeathPlay::Sync
    } else if world.model_state(object)?.appearance == SHORT_BLEND_APPEARANCE {
        DeathPlay::OnceShort
    } else {
        DeathPlay::Once
    };
    Some((row, play))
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
    fn the_host_death_step_matches_core_for_held_placed_and_looping_deaths() {
        let mut world = paragon_core::world::World::default();
        let object = world.add(ObjectType::Creature, "dying", "", 0, paragon_core::math::Vec3::ZERO);
        for (appearance, death_row, sync, held, flags, current, expected) in [
            (0, 0, 0, 0, 0, PAUSE_ROW, (DIE, DeathPlay::Once)),
            (
                SHORT_BLEND_APPEARANCE,
                0,
                0,
                0,
                0,
                PAUSE_ROW,
                (DIE, DeathPlay::OnceShort),
            ),
            (0, 0, 1, 0, 0, PAUSE_ROW, (DIE, DeathPlay::Sync)),
            (0, 0, 1, 2, 0, PAUSE_ROW, (DIE, DeathPlay::Held)),
            (0, 0, 0, 1, 4, DIE, (DEAD, DeathPlay::Loop)),
            (0, 1, 0, 1, 4, DIE, (DIE, DeathPlay::Held)),
        ] {
            let mut effect = paragon_core::game::effects::EffectData {
                kind: DEATH_EFFECT,
                animation: DIE,
                flags,
                ..default()
            };
            effect.script.set_int(DEATH_ROW, death_row);
            effect.script.set_int(1, sync);
            effect.engine.set_flag(DEATH_HELD_FLAG, held);
            *world.effects_mut(object).unwrap() = vec![effect].into();
            world.model_state_mut(object).unwrap().appearance = appearance;
            assert_eq!(death_step(&world, &DeathTables, object, current), Some(expected));
            assert_eq!(
                death::death_step(&mut world, &DeathTables, object, current),
                Some(expected)
            );
        }
    }

    #[test]
    fn the_host_sync_death_record_matches_core_for_the_creator_and_victim() {
        let mut world = paragon_core::world::World::default();
        let creator = world.add(ObjectType::Creature, "creator", "", 0, paragon_core::math::Vec3::ZERO);
        let victim = world.add(ObjectType::Creature, "victim", "", 0, paragon_core::math::Vec3::ZERO);
        world.model_state_mut(victim).unwrap().appearance = paragon_core::game::combat::deathblow::DWARF_APPEARANCE;
        let mut effect = paragon_core::game::effects::EffectData {
            kind: DEATH_EFFECT,
            creator,
            ..default()
        };
        effect.script.set_int(DEATH_ROW, 1);
        effect.script.set_object(1, victim);
        for object in [creator, victim] {
            *world.effects_mut(object).unwrap() = vec![effect.clone()].into();
            let mut alignment = SyncAlign::new(object);
            sync_death_record(&world, &DeathTables, object)
                .unwrap()
                .apply(&mut alignment);
            sync::sync_death_shown(&mut world, &DeathTables, object);
            assert_eq!(world.sync_align(object), Some(&alignment));
        }
    }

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
    use super::{ControllerOffAt, WorldClock, controller_off};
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
        app.world_mut().resource_mut::<WorldClock>().now = 2.0;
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
