//! A creature's death played, as ExecuteEffect's sub-action 51 (0x007AAC10) plays its death effect. The death
//! effect (paragon-script's effects.rs) puts it in `World::dying`; here what it was doing is dropped and the effect's animation
//! (+0x34, `paragon_script::death_shown`: anim_base's Die 250 for an ordinary death, a deathblow's React) is played, then the
//! loop it goes on to (the row's TransitionTo: Die's is Dead, 3) held; the death is finished (EVENT_TYPE_DEATH on its script)
//! when the animation's step ends, by `play_death`. An unsync death plays `(anim, 1.0, 2.5, 0)`, its timer the clip's
//! length (0x007AB1D4-0x007AB24C); a sync death (a deathblow's) goes through 0x007A7290 to 0x007A4D50, which plays the React
//! at blend 3.0 (its record's +0x24 is 1.0) and sets the timer to the React's AnimationStepLength (read 2026-10-23). The
//! exe's sub-action then plays Dead (3) held each tick (DAOLib dev/COMBAT.md); that the creature enters it by its clip's
//! TransitionTo once the clip ends is inferred. With no clip, the death is left to paragon-script's DEATH_DELAY. A creature
//! raised again (its health above 0 again: IsDead is derived from health) stands.
//!
//! A decaying corpse's fade (`fade_corpses`) is here too.

use super::abilities::Casting;
use super::install_data::InstallData;
use super::performer::{BLEND, Performer, TRANSITION_BLEND, load_row, row_loops, row_transition};
use super::{ScriptObject, ScriptWorld, creature_clock};
use crate::creature::anim::{StepRows, animation_step_length};
use crate::creature::clipset::{ClipSet, Next};
use bevy::prelude::*;

/// A figure's mesh while its corpse fades (`fade_corpses`): its enhanced material made its own.
#[derive(Component)]
pub(crate) struct Fading;

/// A decaying corpse's fade (decay.rs, the creature's alpha at +0x190, 1 to 0 over its last 2 s): drawn as the game's
/// mml_fOpacityMultiplier over its character materials, which blend while it is below 1 (the corpse is destroyed when
/// the fade ends, so nothing is put back). The vanilla path's character materials are the figure's own (level.rs makes
/// one per part); the enhanced path's are shared by key, so a fading mesh is given its own copy first.
pub(super) fn fade_corpses(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    creatures: Query<(Entity, &ScriptObject)>,
    children: Query<&Children>,
    mut meshes: Query<(&mut crate::render::render_path::PathMaterials, Has<Fading>)>,
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, object) in &creatures {
        let Some(alpha) = world.0.get(object.0).and_then(|o| o.creature.decay.fade) else {
            continue;
        };
        for part in children.iter_descendants(entity) {
            if let Ok((mut materials, fading)) = meshes.get_mut(part) {
                fade_part(
                    &mut commands,
                    part,
                    &mut materials,
                    fading,
                    alpha,
                    &mut characters,
                    &mut standard,
                );
            }
        }
    }
}

/// One mesh faded to `alpha`: mml_fOpacityMultiplier on its vanilla character material and the enhanced material's
/// alpha, both blended. The first fade makes the materials its own (`Fading`), as the enhanced path's are shared by key,
/// and a model drawn at run time (an arrow, arrows.rs) shares its vanilla ones with those drawn with it.
pub(crate) fn fade_part(
    commands: &mut Commands,
    part: Entity,
    materials: &mut crate::render::render_path::PathMaterials,
    fading: bool,
    alpha: f32,
    characters: &mut Assets<crate::render::material::DaoCharacter>,
    standard: &mut Assets<StandardMaterial>,
) {
    if !fading {
        if let crate::render::render_path::Vanilla::Character(handle) = &materials.vanilla
            && let Some(own) = characters.get(handle).cloned()
        {
            materials.vanilla = crate::render::render_path::Vanilla::Character(characters.add(own));
        }
        if let Some(own) = standard.get(&materials.enhanced).cloned() {
            materials.enhanced = standard.add(own);
        }
        commands.entity(part).insert(Fading);
    }
    if let crate::render::render_path::Vanilla::Character(handle) = &materials.vanilla
        && let Some(mut m) = characters.get_mut(handle)
    {
        m.params.misc.x = alpha;
        // AnimBase::ApplyModelOpacity (0x00A61280): the model's opacity blends the pass over its own state.
        m.state = m.state.faded(crate::render::state::FadeMode::Model);
    }
    if let Some(mut m) = standard.get_mut(&materials.enhanced) {
        m.base_color.set_alpha(alpha);
        m.alpha_mode = AlphaMode::Blend;
    }
}

/// anim_base's Die and Dead (the loop it ends in).
pub const DEATHS: [i32; 2] = [DIE, DEAD];
const DIE: i32 = 250;
const DEAD: i32 = 3;

/// A creature whose death is being played or played out. The death's clip hands to the loop it goes on to by the clip set's
/// Done rule (`ClipSet::then`, 0x00696C50).
#[derive(Component)]
pub(crate) struct Dying;

/// The death hooks the script world asked the host for. A SimulateDeath applied to a creature with no death on top
/// (`World::death_notices`, 0x007A0E30) runs the holder's slot 0x78, `SEffectsHolder_OnDeath` 0x006B3620: its look-at back to
/// neutral and its movement controller hard-stopped (`MovementController::HardStop` 0x00A63AF0, [`hard_stop`]); its
/// `LiftObstacle` and `RefreshTriggerMembership` are not done here (the stamps and triggers follow a creature's life and
/// position, not this event: a playing-dead creature keeps its stamp, which the exe's hook lifts: left to the movement
/// side).
///
/// `World::physics_released` (a creature's DEATH with a decay behaviour other than 2: `DestroyPhysicsController`) is
/// drained and does nothing here: the creature's collision body is its walker's, which the other walkers take as an obstacle
/// and which lives in walk.rs's controller (a corpse is dropped as an obstacle there by `creature_dead`, not by this
/// release). A change that makes the release exact is inside that controller, paragon-agent's; until then the queue is
/// emptied so it does not grow.
pub(super) fn death_hooks(
    mut commands: Commands,
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(Entity, &ScriptObject, &mut Performer, &mut crate::world::level::Walker)>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
) {
    world.0.physics_released.clear();
    if world.0.death_notices.is_empty() {
        return;
    }
    let notices = std::mem::take(&mut world.0.death_notices);
    for (entity, object, mut performer, mut walker) in &mut creatures {
        if !notices.contains(&object.0) {
            continue;
        }
        super::performer::hard_stop(&mut commands, entity, &mut performer, &mut walker);
        for (of, mut look) in &mut figures {
            if of.0 == entity {
                look.neutral();
            }
        }
    }
}

#[allow(clippy::type_complexity)]
pub(super) fn die(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut commands: Commands,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut crate::world::level::Walker,
        Option<&Dying>,
        &Transform,
        Option<(
            &AnimationGraphHandle,
            &crate::world::level::ClipRest,
            &crate::world::level::ClipTree,
        )>,
    )>,
) {
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    for (entity, object, mut performer, mut player, mut transitions, mut walker, dying, place, figure) in &mut creatures
    {
        let dead = world.0.creature_dead(object.0);
        match (dying, dead) {
            (None, false) => {}
            (Some(_), false) => {
                commands.entity(entity).remove::<Dying>();
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
            }
            // The death's clip played out: the clip set's Done rule hands it to the loop.
            (Some(_), true) => {}
            (None, true) => {
                commands.entity(entity).remove::<Casting>();
                performer.until = None;
                performer.attack = None;
                // A death in a start clip must not become a stop clip over the corpse (inferred, #169: the controller's
                // answer to a death is unread; HardStop 0x00A63AF0 is the idle-at-once it is taken as).
                super::performer::hard_stop(&mut commands, entity, &mut performer, &mut walker);
                // The death effect's animation and whether it is a sync death; a creature dead with none (its health
                // set to 0 alone) plays Die.
                let (row, sync) = paragon_script::death_shown(&world.0, object.0).unwrap_or((DIE, false));
                let pause = performer.pause;
                let mut clip_of = |row: i32| match figure {
                    Some((graph, rest, tree)) => load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        row,
                    ),
                    None => performer.clips.get(&row).copied(),
                };
                let (shown, clip) = match clip_of(row) {
                    Some(c) => (row, Some(c)),
                    None => (DIE, clip_of(DIE)),
                };
                // The death's time: AnimationStepLength of the row (0x006957A0, the sub-action's timer at 0x007AB1D4), its
                // chain of lengths to the first loop. The clip events 0x1F and 0x20 (a sync death's) are not read here
                // (inferred, #169): no killer's rows added.
                let mut lengths = std::collections::HashMap::new();
                let mut at = shown;
                for _ in 0..6 {
                    if let Some((_, seconds)) = clip_of(at) {
                        lengths.insert(at, (seconds * 1000.0) as i32);
                    }
                    at = row_transition(&data, at);
                    if at <= 0 {
                        break;
                    }
                }
                let step_seconds = animation_step_length(
                    &StepRows {
                        length_ms: &|r| lengths.get(&r).copied().unwrap_or(0),
                        has_node: &|r| lengths.contains_key(&r),
                        loops: &|r| row_loops(&data, r),
                        transition_to: &|r| row_transition(&data, r),
                        event_ms: &|_, _| None,
                        killer: None,
                    },
                    shown,
                ) as f32
                    / 1000.0;
                if let Some((node, _)) = clip {
                    let seconds = step_seconds;
                    transitions.play_row(&mut player, shown, node, if sync { TRANSITION_BLEND } else { BLEND });
                    // The death's clip on to its TransitionTo and the first loop, the dead loop (3) where there is none.
                    // Not Done's own: a death row is State 1, which 0x00696C50 sends to FadeOutFinishedAnimation (0x006AA8F0,
                    // 0x00694E90: weight 0, the clip stopped, nothing played). The dead loop comes from the ExecuteEffect
                    // sub-action (`(3, 1.0, -2.0, loop)` at 0x007AB368, DAOLib COMBAT.md); this hand over at 1/3 s is
                    // inferred (#169).
                    let ended_in_loop = transitions.follow(
                        shown,
                        pause,
                        |r| match row_transition(&data, r) {
                            0 => DEAD,
                            n => n,
                        },
                        |r| row_loops(&data, r),
                        |r| clip_of(r).map(|c| c.0),
                    );
                    if !ended_in_loop && let Some((dead, _)) = clip_of(DEAD) {
                        transitions.and_then(Next::looping(dead, Some(DEAD)));
                    }
                    paragon_script::play_death(&mut world.0, object.0, seconds);
                    info!(
                        "{now:.2} s: object {} dies: animation {shown}{} ({seconds:.2} s)",
                        object.0,
                        if sync { ", a sync death" } else { "" }
                    );
                } else if let Some((dead, _)) = clip_of(DEAD) {
                    transitions.play_row(&mut player, DEAD, dead, BLEND).repeat();
                }
                // A death clip with a gob track moves the dying creature (the deathblow's `sw_dblow_die_v1`), by its root
                // motion through the controller (#402), with no placement lerp [INFERRED: the death effect's placement,
                // if any, is not read].
                if let (Some((_, _, tree)), Some((_, length))) = (figure, clip) {
                    super::performer::effects::start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        shown,
                        length,
                        place.translation,
                        walker.facing,
                        None,
                    );
                }
                commands.entity(entity).insert(Dying);
            }
        }
    }
}
