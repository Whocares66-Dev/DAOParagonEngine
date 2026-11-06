//! The rings under the creatures and at the aim, which the engine makes effects of: a selection ring is an effect on the
//! creature it stands under (`selection_rings`, 0x006AAC50), the aimed ability's mark one placed at its location (`aim_ring`).

use crate::render::render_path::AreaLook;
use crate::render::vfx::asset::EffectLibrary;
use crate::render::vfx::materials::VfxAssets;
use crate::render::vfx::playing::{DURATION, VisualEffect, end, spawn_visual};
use crate::render::vfx::start::{LocationAnchor, spawn_effect};
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::prelude::*;
use paragon_core::GameMode;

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

impl Ring {
    /// The effect drawing the ring.
    pub(crate) fn effect(&self) -> Entity {
        self.0
    }
}

/// vfx_base's "Party Member" (`SR_PTY`, its sizes 0.35, 1.3 and 2.1 to the owner's PerSpace) and "Party Member Targeted"
/// (`SR_PTYt`), the ring of the member controlled.
const RING_PARTY: i64 = 30005;

const RING_CONTROLLED: i64 = 30006;

/// The ring of a creature that is neither in the party nor hostile, while it is in combat (0x7532).
const RING_NEUTRAL: i64 = 30002;

/// The enemy's ring (0x753B) and the one of the enemy under the cursor (0x753C); their `+0xE` rows are the same two when the
/// controlled creature has [`RING_ABILITY`].
const RING_ENEMY: i64 = 30011;

const RING_ENEMY_TARGETED: i64 = 30012;

const RING_ABILITY_ROW_OFFSET: i64 = 14;

/// The ability whose holder, controlled, makes an enemy's rings the `+0xE` ones (`HasAbility(controlled, 0x15, 0)` at
/// 0x006AAD5F; abi_base row 21, which the table lists as COMBAT_MOVEMENT: the user's reading of it as the backstab is not
/// checked, INFERRED, #169).
const RING_ABILITY: i32 = 0x15;

/// `IsHostile` (+0x4E8) as `RestoreState` (0x006A8AC0, 0x006A8BC8) and `OnGroupChanged` (0x006B8250) keep it: the relation
/// (0x0064B9A0) of the creature's group (+0x3C0) to the party leader's, read as 1; a stored flag the engine recomputes at
/// those two, so read here from the groups as they are. A creature or leader that is not there is not hostile (0x006A8BF1).
/// A reaction override (SetReactionOverride) is the object-to-object test's (0x0064B900), not this one's.
fn hostile_to_leader(w: &paragon_core::World, id: u32) -> bool {
    // A group not given is the constructor's -1 (0x00699670), hostile to nothing.
    let group = |o: u32| w.get(o).map(|o| o.state.get("group").copied().unwrap_or(-1));
    match (group(id), group(paragon_core::leader(w))) {
        (Some(creature), Some(leader)) => w.hostile(creature, leader),
        _ => false,
    }
}

/// What `CCCreature::UpdateSelectionRing` (0x006AAC50) reads of a creature once its mode (slot 0x40), its death (slot 0x1D0)
/// and its deactivation (+0x421) have let it through.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RingInputs {
    /// Active in the party (+0x4F8, `IsInParty`), and the one controlled (`ForScript_IsControlled`).
    pub party: bool,
    pub controlled: bool,
    /// Seen by the party (+0xB80, (`CreatureData::seen_by_party`)) and interactive (+0x42C).
    pub seen: bool,
    pub interactive: bool,
    /// Hostile (+0x4E8, `IsHostile`), in the combat state (+0x624, set by `SetCombatState` for state 1) and under the
    /// cursor (+0xA10, `SetCursorTargeted` 0x006AAE00, from `UpdateSelectedTargetMarker` 0x00712700).
    pub hostile: bool,
    pub in_combat: bool,
    pub targeted: bool,
    /// The creature controlled has [`RING_ABILITY`].
    pub controlled_has_ability: bool,
}

/// The ring row the engine gives a creature (0x006AAC50 to `SetSelectionVfx` 0x006A5F90), none for 0.
pub(crate) fn ring_row(i: RingInputs) -> Option<i64> {
    if i.party {
        return Some(if i.controlled { RING_CONTROLLED } else { RING_PARTY });
    }
    if !(i.seen && i.interactive) {
        return None;
    }
    let plus = if i.controlled_has_ability {
        RING_ABILITY_ROW_OFFSET
    } else {
        0
    };
    if i.hostile {
        Some(if i.targeted { RING_ENEMY_TARGETED } else { RING_ENEMY } + plus)
    } else {
        i.in_combat.then_some(RING_NEUTRAL)
    }
}

/// The rings under the creatures: a creature's ring is the engine's own effect (`CCCreature` +0xA08 its handle, +0xA0C its
/// row), placed by 0x006A5F90 (the old one removed through `VfxManager::Remove`, the new made by `VfxManager::Place` on
/// the creature with no location) with the row 0x006AAC50 chooses ([`ring_row`]); none for one whose slot 0x1D0 answers 1
/// or whose deactivation is pending (+0x421). 0x006AAC50's first test is
/// the current game mode's slot 0x40 (the client's +0x114, its +0x74), which takes every ring away where it answers
/// no: `GameModeCombat`'s answers yes (0x004137C0); `GameModeExplore`'s (0x0070B540) yes in combat (its +0x5C 1), or
/// with the explore camera in the tactical view (`CameraControllerExplore` slot 0x3C, 0x0076EF50: its +0x90, the view
/// flag zc < 0.5, CAMERA.md), or with input state 0x3A held; every other mode's (dialog, cutscene, GUI, ...) is the
/// base's no (0x005C5E80). Inferred: input state 0x3A, whose binding is not read, taken as never held; that the slot
/// 0x1D0's 1 is death; that the cursor's creature (the glow's hover) is the global 0x00C06798 the target marker keeps; that
/// `IsHostile` is hostility to the creature controlled (the setter's test 0x0064B9A0, not read whole). The engine
/// re-chooses when its callers ask (a cursor change, a perception change, a mode change); here every frame.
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
    roots: Query<Entity, With<LevelRoot>>,
    camera: Option<Res<crate::camera::GameCamera>>,
    glow: Option<Res<crate::render::glow::ObjectGlow>>,
) {
    let Ok(level_root) = roots.single() else { return };
    let w = &world.0;
    // The mode's slot 0x40: combat, or explore with the camera in the tactical view (0x0070B540).
    let shown = match w.interface.game_mode {
        GameMode::Combat => true,
        GameMode::Explore => camera.is_some_and(|c| c.is_on() && c.tactical()),
        _ => false,
    };
    let members = paragon_core::party_members(w);
    let controlled = paragon_core::controlled(w);
    let hover = glow.as_deref().and_then(|g| g.hover);
    let controlled_has_ability = w.get(controlled).is_some_and(|c| c.abilities.contains(&RING_ABILITY));
    for (entity, object, ring) in &objects {
        let want = w
            .get(object.0)
            .filter(|o| shown && o.active && o.kind == paragon_core::ObjectType::Creature && !w.is_dead(object.0))
            .and_then(|o| {
                ring_row(RingInputs {
                    party: members.contains(&object.0),
                    controlled: object.0 == controlled,
                    seen: o.creature.seen_by_party,
                    interactive: crate::render::glow::interactive(o),
                    hostile: hostile_to_leader(w, object.0),
                    in_combat: o.state.get("combat_state").copied().unwrap_or(0) == 1,
                    targeted: hover == Some(object.0),
                    controlled_has_ability,
                })
            });
        if ring.and_then(|r| rings.get(r.0).ok()).map(|r| r.row) == want {
            continue;
        }
        if let Some(r) = ring {
            end(&mut commands, r.0);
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
        spawn_visual(
            &mut commands,
            (
                Name::new(format!("ring {row} on {}", object.0)),
                RingOf { creature: entity, row },
            ),
            effect,
        );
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
        if effects.contains(p.0) {
            end(&mut commands, p.0);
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
    let entity = spawn_visual(&mut commands, Name::new(format!("vfx {} aim", mark.row)), effect);
    *placed = Some((entity, anchor, mark.row, mark.generation));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(hostile: bool) -> RingInputs {
        RingInputs {
            seen: true,
            interactive: true,
            hostile,
            ..RingInputs::default()
        }
    }

    /// 0x006AAC50: the party's rows need nothing else; a creature outside it needs to be seen and interactive; a hostile one
    /// has 30011, 30012 under the cursor, and both +14 with the controlled creature's ability; a neutral one 30002 only in
    /// the combat state.
    #[test]
    fn the_ring_is_chosen_as_the_engine_chooses_it() {
        let party = RingInputs {
            party: true,
            ..RingInputs::default()
        };
        assert_eq!(ring_row(party), Some(30005));
        assert_eq!(
            ring_row(RingInputs {
                controlled: true,
                ..party
            }),
            Some(30006)
        );
        // Not seen or not interactive: none, whatever else.
        assert_eq!(
            ring_row(RingInputs {
                seen: false,
                ..seen(true)
            }),
            None
        );
        assert_eq!(
            ring_row(RingInputs {
                interactive: false,
                ..seen(true)
            }),
            None
        );
        assert_eq!(ring_row(seen(true)), Some(30011));
        assert_eq!(
            ring_row(RingInputs {
                targeted: true,
                ..seen(true)
            }),
            Some(30012)
        );
        let able = RingInputs {
            controlled_has_ability: true,
            ..seen(true)
        };
        assert_eq!(ring_row(able), Some(30025));
        assert_eq!(ring_row(RingInputs { targeted: true, ..able }), Some(30026));
        assert_eq!(ring_row(seen(false)), None);
        assert_eq!(
            ring_row(RingInputs {
                in_combat: true,
                ..seen(false)
            }),
            Some(30002)
        );
        // A neutral one is not targeted nor changed by the ability.
        assert_eq!(
            ring_row(RingInputs {
                in_combat: true,
                targeted: true,
                controlled_has_ability: true,
                ..seen(false)
            }),
            Some(30002)
        );
    }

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
