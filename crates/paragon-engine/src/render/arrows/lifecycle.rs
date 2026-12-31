//! Projectile drawing cleanup, trail switching, and impact fades.

use super::creature::Drawn;
use super::fired::Fired;
use crate::render::material_fade::{FadeAssets, FadeMode, same_vanilla};
use crate::render::render_path::Vanilla;
use crate::world::level::Install;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use paragon_core::game::combat::projectile_manager::{ProjectilesCleared, StuckRemoval};
use paragon_core::game::effects::projectiles::Projectile;
use paragon_core::rendering::material_instance::{ModelOpacity, apply_model_opacity};
use paragon_core::world::state::object_table::Objects;
use std::collections::VecDeque;

/// What becomes of an arrow's drawing whose world object went with no arrival drawn: one still in the hand was let go
/// by its command's end (`Commands::ReleaseLookAtAndProjectiles` 0x00745D70 hands it to `RemoveProjectile` 0x00679B90,
/// which destroys it with no impact and no fade) and goes; one in flight lands where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gone {
    Released,
    CutOff,
}

/// [`Gone`] for an arrow drawn, its world object's projectile part `projectile` (none where its object went), none
/// while its object stands or once it has arrived.
pub(super) fn gone(
    projectile: Option<&paragon_core::game::effects::projectiles::Projectile>,
    d: &Drawn,
) -> Option<Gone> {
    if d.landed || projectile.is_some() {
        return None;
    }
    Some(if d.flying { Gone::CutOff } else { Gone::Released })
}

/// The arrows whose world object went with no arrival drawn ([`Gone`]).
pub(super) fn remove_projectiles(
    mut commands: Commands,
    table: Res<Objects>,
    projectiles: Query<&Projectile>,
    install: Res<Install>,
    arrows: Query<(Entity, &Drawn), Without<crate::render::vfx::Landed>>,
) {
    for (entity, d) in &arrows {
        let projectile = table.entity(d.key).and_then(|entity| projectiles.get(entity).ok());
        match gone(projectile, d) {
            Some(Gone::CutOff) => {
                commands
                    .entity(entity)
                    .insert(crate::render::vfx::Landed::of_row(&install.0, d.row));
            }
            Some(Gone::Released) => commands.entity(entity).despawn(),
            None => {}
        }
    }
}

/// The arrows stuck in a creature whose appearance changed go at once:
/// `CProjectileManager::RemoveProjectilesStuckInTarget` (0x00679A00, from `CCCreature::SetAppearance` 0x006C15AA) calls
/// the manager's slot 0, `RemoveProjectile` (0x00679B90, vtable 0x00B0D928), on each projectile that is stuck (+0x441)
/// with the creature its target (+0x4C0), which destroys it with no fade. Core tells the creature as a [`StuckRemoval`]
/// at the change; a creature told twice is one removal, its arrows gone at the first.
pub(super) fn unstick_arrows(
    mut commands: Commands,
    mut removals: MessageReader<StuckRemoval>,
    arrows: Query<(Entity, &Drawn)>,
    mut targets: Local<HashSet<u32>>,
) {
    if removals.is_empty() {
        return;
    }
    targets.clear();
    targets.extend(removals.read().map(|r| r.target));
    for (entity, d) in &arrows {
        if d.stuck_in.is_some_and(|target| targets.contains(&target)) {
            commands.entity(entity).despawn();
        }
    }
}

/// Every projectile's drawing gone at once, with no fade, as core clears the projectiles (`RemoveAllProjectiles`
/// 0x006799A0, [`ProjectilesCleared`]): each id goes to `RemoveProjectile` (0x00679B90), which deletes it whatever its
/// state, so an arrow stuck in its target or fading (states 3 and 4) goes with one held or in flight.
pub(super) fn clear_drawings(
    mut commands: Commands,
    mut cleared: MessageReader<ProjectilesCleared>,
    drawn: Query<Entity, Or<(With<Drawn>, With<Fired>)>>,
) {
    if cleared.read().count() == 0 {
        return;
    }
    for entity in &drawn {
        commands.entity(entity).try_despawn();
    }
}

/// A projectile's weapon trails (the arrow's `Cylinder01`; trails.rs), as core's `weapon_trails_on` says: off in the
/// hand, on in flight, off at the arrival to fade out, and never with a crust effect. Applies to both creature arrows
/// (`Drawn`) and script/placeable projectiles (`Fired`). Each frame, as the model's nodes are made after the arrow.
pub(super) fn arrow_trails(
    arrows: Query<(Entity, Option<&Drawn>, Option<&Fired>), Or<(With<Drawn>, With<Fired>)>>,
    children: Query<&Children>,
    mut trails: Query<&mut crate::render::trails::WeaponTrail>,
    mut pending: Local<VecDeque<Entity>>,
) {
    for (entity, drawn, fired) in &arrows {
        let on = if let Some(d) = drawn {
            paragon_core::game::effects::projectiles::weapon_trails_on(d.flying, d.landed, d.crust)
        } else if let Some(f) = fired {
            paragon_core::game::effects::projectiles::weapon_trails_on(true, f.landed, f.crust)
        } else {
            continue;
        };
        for node in descendants(entity, &children, &mut pending) {
            if let Ok(mut trail) = trails.get_mut(node) {
                trail.switch(on, false);
            }
        }
    }
}

/// `CProjectile::StopAttachedEffect` (0x007E6860, from `Arrive` 0x007E90B0 at 0x007E90C7): the effect placed on a
/// projectile (+0x480, its crust: `PlacedEffect`) is stopped as it arrives, not at once (`VfxManager::Remove`
/// 0x0079EAE0 with 0), so it plays its cessation while the model stays. The model's own effect (`ModelEffect`, held)
/// plays on until the stay is over (`Landed`).
pub(super) fn stop_attached_effect(
    mut commands: Commands,
    arrived: Query<Entity, (Added<crate::render::vfx::Landed>, Or<(With<Drawn>, With<Fired>)>)>,
    mut effects: Query<(Entity, &mut crate::render::vfx::playing::VisualEffect)>,
) {
    for projectile in &arrived {
        for (entity, mut effect) in &mut effects {
            if effect.owner == projectile && !effect.life.lasts_while_its_owner() && !effect.life.is_stopping() {
                crate::render::vfx::playing::stop(&mut commands, entity, &mut effect);
            }
        }
    }
}

/// An arrow's or a script projectile's removal fading it (AlphaFade, `Landed::alpha`): over every mesh in its model
/// (`DaoCharacter` and `DaoStatic`, covering `Prop.mat` ballista bolts as well as `Weapon.mat` arrows).
pub(super) fn fade_arrows(
    mut commands: Commands,
    arrows: Query<(Entity, &crate::render::vfx::Landed), Or<(With<Drawn>, With<Fired>)>>,
    children: Query<&Children>,
    mut meshes: Query<&mut crate::render::render_path::PathMaterials>,
    mut fade: FadeAssets,
    mut pending: Local<VecDeque<Entity>>,
) {
    for (entity, landed) in &arrows {
        let Some(alpha) = landed.alpha() else { continue };
        let fading_step = matches!(apply_model_opacity(alpha), ModelOpacity::Faded(_));
        for part in descendants(entity, &children, &mut pending) {
            let Ok(mut materials) = meshes.get_mut(part) else {
                continue;
            };
            if !matches!(materials.vanilla, Vanilla::Character(_) | Vanilla::Static(_)) {
                continue;
            }
            let already_faded = materials
                .override_state
                .as_deref()
                .is_some_and(|ov| ov.fade.is_some() && same_vanilla(&materials.vanilla, &ov.own));
            let materials = if already_faded && fading_step {
                // Subsequent fade steps update the private material asset in place.
                materials.bypass_change_detection()
            } else {
                &mut *materials
            };
            fade.set_grouped(&mut commands, part, entity, materials, alpha, FadeMode::Model);
        }
    }
}

/// Walk the model breadth first, reusing the queue across models and frames.
fn descendants<'a>(
    root: Entity,
    children: &'a Query<&Children>,
    pending: &'a mut VecDeque<Entity>,
) -> impl Iterator<Item = Entity> + 'a {
    if let Ok(parts) = children.get(root) {
        pending.extend(parts.iter());
    }
    std::iter::from_fn(move || {
        let part = pending.pop_front()?;
        if let Ok(parts) = children.get(part) {
            pending.extend(parts.iter());
        }
        Some(part)
    })
}
