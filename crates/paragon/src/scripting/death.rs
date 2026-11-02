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
use super::performer::{BLEND, Performer, TABLE_ANIMATIONS, TRANSITION_BLEND, load_row};
use super::{ScriptObject, ScriptWorld, creature_clock};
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
        m.alpha_mode = AlphaMode::Blend;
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

/// A creature whose death is being played: whether its loop has begun, the death's clip and the loop it goes on to.
#[derive(Component)]
pub(crate) struct Dying {
    looped: bool,
    clip: Option<AnimationNodeIndex>,
    then: Option<AnimationNodeIndex>,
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
        &mut AnimationTransitions,
        &mut crate::world::level::Walker,
        Option<&mut Dying>,
        Option<(
            &AnimationGraphHandle,
            &crate::world::level::ClipRest,
            &crate::world::level::ClipTree,
        )>,
    )>,
) {
    use paragon_script::Data;
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    for (entity, object, mut performer, mut player, mut transitions, mut walker, dying, figure) in &mut creatures {
        let dead = world.0.creature_dead(object.0);
        match (dying, dead) {
            (None, false) => {}
            (Some(_), false) => {
                commands.entity(entity).remove::<Dying>();
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
            }
            // The death's clip played out: its loop held.
            (Some(mut dying), true) => {
                if let (false, Some(clip), Some(then)) = (dying.looped, dying.clip, dying.then)
                    && player.animation(clip).is_none_or(|a| a.is_finished())
                {
                    transitions.play(&mut player, then, BLEND).repeat();
                    dying.looped = true;
                }
            }
            (None, true) => {
                commands.entity(entity).remove::<Casting>();
                performer.until = None;
                performer.moving = false;
                performer.attack = None;
                walker.stop(true);
                walker.stop_pending = false;
                walker.speed = 0.0;
                // The death effect's animation and whether it is a sync death; a creature dead with none (its health
                // set to 0 alone) plays Die.
                let (row, sync) = paragon_script::death_shown(&world.0, object.0).unwrap_or((DIE, false));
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
                let after = data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", shown, "").unwrap_or(0);
                let then = (after != 0)
                    .then(|| clip_of(after))
                    .flatten()
                    .or_else(|| clip_of(DEAD))
                    .map(|c| c.0);
                if let Some((node, seconds)) = clip {
                    transitions.play(&mut player, node, if sync { TRANSITION_BLEND } else { BLEND });
                    paragon_script::play_death(&mut world.0, object.0, seconds);
                    info!(
                        "{now:.2} s: object {} dies: animation {shown}{} ({seconds:.2} s)",
                        object.0,
                        if sync { ", a sync death" } else { "" }
                    );
                } else if let Some(node) = then {
                    transitions.play(&mut player, node, BLEND).repeat();
                }
                commands.entity(entity).insert(Dying {
                    looped: clip.is_none(),
                    clip: clip.map(|c| c.0),
                    then,
                });
            }
        }
    }
}
