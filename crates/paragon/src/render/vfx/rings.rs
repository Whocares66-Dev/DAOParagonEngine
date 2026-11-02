//! The rings under the creatures and at the aim, which the engine makes effects of: a selection ring is an effect on the
//! creature it stands under (`selection_rings`, 0x006AAC50), the aimed ability's mark one placed at its location (`aim_ring`).

use crate::render::render_path::AreaLook;
use crate::render::vfx::asset::EffectLibrary;
use crate::render::vfx::materials::VfxAssets;
use crate::render::vfx::playing::{DURATION, VisualEffect, end};
use crate::render::vfx::start::{LocationAnchor, spawn_effect};
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::prelude::*;
use paragon_script::GameMode;

/// On the effect that draws a creature's selection ring: the creature it stands under, and its row. The creature's
/// [`Ring`] is the other end, so it goes with the effect (the effect's nodes are the creature's children, and a shape change
/// takes them with the figure: the ring is drawn again for the new one).
#[derive(Component)]
#[relationship(relationship_target = Ring)]
pub(crate) struct RingOf {
    #[relationship]
    creature: Entity,
    row: i64,
}

/// The selection ring a creature stands in: the effect drawing it (a [`RingOf`]).
#[derive(Component)]
#[relationship_target(relationship = RingOf)]
pub(crate) struct Ring(Entity);

/// vfx_base's "Party Member" (`SR_PTY`, its sizes 0.35, 1.3 and 2.1 to the owner's PerSpace) and "Party Member Targeted"
/// (`SR_PTYt`), the ring of the member controlled.
const RING_PARTY: i64 = 30005;

const RING_CONTROLLED: i64 = 30006;

/// The rings under the party: a creature's ring is the engine's own effect (`CCCreature` +0xA08 its handle, +0xA0C its
/// row), placed by 0x006A5F90 (the old one removed through `VfxManager::Remove`, the new made by `VfxManager::Place` on
/// the creature with no location) with the row 0x006AAC50 chooses: for a party member 30005, or 30006 for the one
/// controlled (`ForScript_IsControlled`); none for one whose slot 0x1D0 answers 1 or whose deactivation is pending
/// (+0x421). The other creatures' rings (30002 neutral, 30011 and 30012 an enemy and the one targeted, 30025 and
/// 30026 with a backstab) want flags not read (+0xB80, +0x42C, +0xA10), and are not drawn. 0x006AAC50's first test is
/// the current game mode's slot 0x40 (the client's +0x114, its +0x74), which takes every ring away where it answers
/// no: `GameModeCombat`'s answers yes (0x004137C0); `GameModeExplore`'s (0x0070B540) yes in combat (its +0x5C 1), or
/// with the explore camera in the tactical view (`CameraControllerExplore` slot 0x3C, 0x0076EF50: its +0x90, the view
/// flag zc < 0.5, CAMERA.md), or with input state 0x3A held; every other mode's (dialog, cutscene, GUI, ...) is the
/// base's no (0x005C5E80). Inferred: input state 0x3A, whose binding is not read, taken as never held; that the slot
/// 0x1D0's 1 is death.
#[allow(clippy::too_many_arguments)]
pub(crate) fn selection_rings(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    objects: Query<(Entity, &ScriptObject, Option<&Ring>)>,
    rings: Query<&RingOf>,
    effects: Query<&VisualEffect>,
    roots: Query<Entity, With<LevelRoot>>,
    camera: Option<Res<crate::camera::GameCamera>>,
) {
    let Ok(level_root) = roots.single() else { return };
    let w = &world.0;
    // The mode's slot 0x40: combat, or explore with the camera in the tactical view (0x0070B540).
    let shown = match w.interface.game_mode {
        GameMode::Combat => true,
        GameMode::Explore => camera.is_some_and(|c| c.on && c.tactical()),
        _ => false,
    };
    let members = paragon_script::party_members(w);
    let controlled = paragon_script::controlled(w);
    for (entity, object, ring) in &objects {
        let want = w
            .get(object.0)
            .filter(|o| {
                shown
                    && o.active
                    && o.kind == paragon_script::ObjectType::Creature
                    && members.contains(&object.0)
                    && !w.is_dead(object.0)
            })
            .map(|_| {
                if object.0 == controlled {
                    RING_CONTROLLED
                } else {
                    RING_PARTY
                }
            });
        if ring.and_then(|r| rings.get(r.0).ok()).map(|r| r.row) == want {
            continue;
        }
        if let Some(r) = ring
            && let Ok(effect) = effects.get(r.0)
        {
            end(&mut commands, r.0, effect);
        }
        let Some(row) = want else { continue };
        let appearance = w.get(object.0).map_or(0, |o| o.appearance);
        let size = library.space_of(&install.0, appearance);
        let Some((asset, scale)) = library.effect(&install.0, &definitions.0, &mut assets, &look, row, size) else {
            continue;
        };
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            entity,
            &[],
            level_root,
            None,
            scale,
        );
        effect.held = true;
        if effect.asset.phases[DURATION].is_some() {
            effect.phase = DURATION;
        }
        commands.spawn((
            Name::new(format!("ring {row} on {}", object.0)),
            effect,
            RingOf { creature: entity, row },
        ));
    }
}

/// The aimed ability's mark (aim.rs [`crate::input::aim::Mark`]; `UpdateAim` 0x00710F80): the engine's effect `g_aimRing`
/// (0x00C0679C), made by `VfxManager::Place` at a location with the model's scale (the record's +8) when its row changes
/// or a new aim begins (0x00C35E74), else moved there (`CCObject::SetPosition`) and, a cone's, turned to its direction
/// (slot 0x1C0); taken away (`VfxManager::Remove`) when there is none. Its rows have no size models (Size1 0), so the
/// owner's size changes nothing. The direction is the location's orientation (from the point back to the caster): the
/// model's +y laid along it, so that the cone (fxg_cone_p, opening along its -y) opens toward the point. INFERRED: the
/// slot 0x1C0's turn is not read; the cone was seen opening toward the cursor in vanilla, as here.
#[allow(clippy::too_many_arguments)]
pub(crate) fn aim_ring(
    mut commands: Commands,
    area: Res<crate::input::aim::AimArea>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    effects: Query<&VisualEffect>,
    mut anchors: Query<&mut Transform, With<LocationAnchor>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut placed: Local<Option<(Entity, Entity, i64, u32)>>,
) {
    let wanted = area.mark;
    let same = |p: &(Entity, Entity, i64, u32)| wanted.is_some_and(|m| (m.row, m.generation) == (p.2, p.3));
    if let Some(p) = placed.as_ref().filter(|p| !same(p)).copied() {
        if let Ok(effect) = effects.get(p.0) {
            end(&mut commands, p.0, effect);
        } else if let Ok(mut e) = commands.get_entity(p.1) {
            e.try_despawn();
        }
        *placed = None;
    }
    let Some(mark) = wanted else { return };
    let rotation = mark
        .direction
        .filter(|d| *d != Vec2::ZERO)
        .map_or(Quat::IDENTITY, |d| Quat::from_rotation_z((-d.x).atan2(d.y)));
    if let Some((_, anchor, _, _)) = *placed {
        if let Ok(mut place) = anchors.get_mut(anchor) {
            place.translation = mark.at;
            place.rotation = rotation;
        }
        return;
    }
    let Ok(level_root) = roots.single() else { return };
    let Some((asset, ratio)) = library.effect(&install.0, &definitions.0, &mut assets, &look, mark.row, 0.0) else {
        return;
    };
    let anchor = commands
        .spawn((
            Name::new(format!("aim mark {}", mark.row)),
            LocationAnchor,
            Transform::from_translation(mark.at).with_rotation(rotation),
            Visibility::default(),
            ChildOf(level_root),
        ))
        .id();
    let mut effect = spawn_effect(
        &mut commands,
        &mut assets.meshes,
        asset,
        anchor,
        &[],
        level_root,
        None,
        mark.scale * ratio,
    );
    effect.held = true;
    effect.anchor = Some(anchor);
    if effect.asset.phases[DURATION].is_some() {
        effect.phase = DURATION;
    }
    let entity = commands
        .spawn((Name::new(format!("vfx {} aim", mark.row)), effect))
        .id();
    *placed = Some((entity, anchor, mark.row, mark.generation));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A creature's ring is the other end of its effect's relationship: the effect gone (its root a child of the creature, so
    /// taken by a shape change), the creature has no ring left to keep, and the ring system draws it for the new figure.
    #[test]
    fn a_ring_goes_with_its_effect() {
        let mut world = World::new();
        let creature = world.spawn_empty().id();
        let effect = world
            .spawn(RingOf {
                creature,
                row: RING_PARTY,
            })
            .id();
        assert_eq!(world.get::<Ring>(creature).map(|r| r.0), Some(effect));
        world.entity_mut(effect).despawn();
        assert!(world.get::<Ring>(creature).is_none());
    }
}
