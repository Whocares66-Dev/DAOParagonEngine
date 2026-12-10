//! Duplicate attached effects onto character creation and party picker figures.
use super::OwnerParts;
use super::hooks::{attach_effect_object, collect_owner_hooks, hook_bones};
use super::spawn::spawn_effect;
use crate::creature::model_parts::CrustHook;
use crate::render::render_path::AreaLook;
use crate::render::vfx::asset::EffectLibrary;
use crate::render::vfx::materials::VfxAssets;
use crate::render::vfx::playing::{kept_life_of, spawn_visual};
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::prelude::*;

/// On the character creation paperdoll's figure: the visual effects rows it wears, as `CopyEquipmentToPaperCreature`
/// (0x007B8950) chose them from the hero's (`paragon_core::game::effects::paperdoll::paperdoll_effect_rows`), started
/// by [`start_paperdoll_effects`] once the figure is drawn.
#[derive(Component, Clone, Debug, Default)]
pub struct PaperEffects(pub Vec<i64>);

/// [`PaperEffects`] started.
#[derive(Component)]
pub(crate) struct PaperEffectsStarted;

/// Starts the effects the paperdoll's figure wears, once, each held on the figure (`DuplicateAttachedEffects` copies
/// them to the figure as they play on the hero). The copies' burst emitters (emit type 1) are hidden (the second loop
/// of 0x007B8950 sets their nodes' flag 0x200 when `emitter+0x414 == 1`): they are not drawn, so the host drops them.
/// The other emitters are presimulated for 2 s (slot +0x88 with (1, 2.0), 0x007B8CCF):
/// [`paragon_core::game::effects::paperdoll::paper_emitter`].
pub(crate) fn start_paperdoll_effects(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    figures: Query<
        (
            Entity,
            Option<&crate::world::level::figures::Paperdoll>,
            Option<&crate::world::level::creature_spawn::ClipTree>,
            &PaperEffects,
        ),
        (Without<super::PaperEffectsStarted>, With<Children>),
    >,
    children: Query<&Children>,
    hooks: Query<&CrustHook>,
    physics: OwnerParts,
    roots: Query<Entity, With<LevelRoot>>,
    mut owner_hooks: Local<Vec<(u8, Entity)>>,
) {
    let Ok(level_root) = roots.single() else { return };
    for (owner, figure, tree, rows) in &figures {
        // The paperdoll's figure once it is drawn; a party picker's stage clone
        // (`GameModePartyPicker::CreateStageClone` 0x007662A0 makes the same call, at 0x007664E0) once its draw has
        // given it its tree.
        let appearance = match (figure, tree) {
            (Some(figure), _) if figure.drawn => figure.appearance,
            (None, Some(tree)) => tree.appearance,
            _ => continue,
        };
        commands.entity(owner).insert(super::PaperEffectsStarted);
        let size = library.appearance_size(&install.0, appearance);
        collect_owner_hooks(&mut owner_hooks, owner, &children, &hooks);
        for &row in &rows.0 {
            let Some((asset, scale)) = library.effect(&install.0, &definitions.0, &mut assets, &look, row, size) else {
                continue;
            };
            // `DuplicateAttachedEffects` (0x0079EF50, the call at 0x007B8B3F) copies only the hero's effects with
            // +0x440 == 1 (the compare at 0x0079F00A..): the crust-attached ones (`AttachToOwnerModel` 0x0079D690 sets
            // it), and whose node is the hero's (+0x14 of the node's owner is the hero, `fromObject`), as every effect
            // held in the hero's list is.
            if !crate::render::vfx::remote::crust_attached(&asset) {
                continue;
            }
            if asset.row.crust && owner_hooks.is_empty() {
                continue;
            }
            let mut effect = spawn_effect(
                &mut commands,
                &mut assets.meshes,
                asset,
                owner,
                &owner_hooks,
                level_root,
                None,
                scale,
                assets.settings.as_deref(),
            );
            attach_effect_object(&mut commands, &effect, &children, &physics.names, level_root);
            let items = &effect.asset.effect.items;
            effect.emitters.retain(|sim| {
                let hide = items[sim.item()]
                    .emitter
                    .as_ref()
                    .map(|e| paragon_core::game::effects::paperdoll::paper_emitter(e.kind))
                    == Some(paragon_core::game::effects::paperdoll::PaperEmitter::Hidden);
                if hide {
                    commands.entity(sim.mesh_entity).despawn();
                }
                !hide
            });
            effect.bones = hook_bones(&effect.asset, &owner_hooks, &physics.parents, &physics.names);
            effect.life = kept_life_of(&effect.asset);
            // The copy's model is given flags 0x3020 (slot 0x9C at 0x007B8BD2): PauseAnimate among them, so it plays on
            // the real clock whatever its row says.
            effect.object_flags = paragon_core::game::effects::paperdoll::paper_copy_flags(effect.object_flags);
            // Each emitter that is not a burst starts presimulated for 2 s (0x007B8CCF: slot 0x88(1, 2.0)).
            effect.presimulate = paragon_core::game::effects::paperdoll::PAPER_PRESIMULATE;
            spawn_visual(&mut commands, Name::new(format!("vfx {row} on the paperdoll")), effect);
        }
    }
}
