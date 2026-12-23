//! Duplicate attached effects onto character creation and party picker figures.
use super::OwnerParts;
use super::bindings::bind_emitter_attachments;
use super::hooks::{bind_effect_root, collect_effect_hooks};
use super::spawn::{EmitterFilter, spawn_effect};
use crate::creature::model_parts::EffectHooks;
use crate::render::vfx::asset::EffectLibrary;
use crate::render::vfx::materials::VfxAssets;
use crate::render::vfx::playing::{kept_life_of, spawn_visual};
use crate::scripting::Draws;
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
/// of 0x007B8950 sets their nodes' flag 0x200 when `emitter+0x414 == 1`): they are not drawn, so the host skips them.
/// The other emitters are presimulated for 2 s (slot +0x88 with (1, 2.0), 0x007B8CCF):
/// [`paragon_core::game::effects::paperdoll::paper_emitter`].
pub(crate) fn start_paperdoll_effects(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    figures: Query<
        (
            Entity,
            Option<&crate::world::level::figures::Paperdoll>,
            Option<&crate::world::level::creature_spawn::ClipTree>,
            Has<crate::creature::model_parts::WeaponHolder>,
            &PaperEffects,
        ),
        (Without<super::PaperEffectsStarted>, With<Children>),
    >,
    objects: Query<(), With<Draws>>,
    children: Query<&Children>,
    hooks: Query<EffectHooks>,
    physics: OwnerParts,
    roots: Query<Entity, With<LevelRoot>>,
    mut owner_hooks: Local<Vec<(u8, Entity)>>,
) {
    let Ok(level_root) = roots.single() else { return };
    for (owner, figure, tree, weapon_model, rows) in &figures {
        // The paperdoll's figure once it is drawn; a party picker's stage clone
        // (`GameModePartyPicker::CreateStageClone` 0x007662A0 makes the same call, at 0x007664E0) once its draw has
        // given it its tree; or a cloned weapon holder carrying built-in equipment VFX.
        let appearance = match (figure, tree, weapon_model) {
            (Some(figure), _, false) if figure.drawn => figure.appearance,
            (None, Some(tree), false) => tree.appearance,
            (_, _, true) => 0,
            _ => continue,
        };
        commands.entity(owner).insert(super::PaperEffectsStarted);
        let size = library.appearance_size(&install.0, appearance);
        collect_effect_hooks(&mut owner_hooks, owner, &children, &hooks, &physics.weapon_holders);
        for &row in &rows.0 {
            let Some((asset, scale)) = library.effect(&install.0, &definitions.0, &mut assets, row, size) else {
                continue;
            };
            let crust_attached = crate::render::vfx::remote::crust_attached(&asset);
            // `DuplicateAttachedEffects` (0x0079EF50, VfxManager.cpp:785-795) copies only crust-bound effects
            // (`+0x440 == 1`) whose model also carries a `CrustHookMap` (`model->GetCrustMap() != 0`) for body
            // figures. Built-in weapon effects follow the weapon model's own attachment rules.
            if !weapon_model && (!crust_attached || !crate::render::vfx::remote::has_crust_map(&asset)) {
                continue;
            }
            let no_hooks = asset.row.crust && owner_hooks.is_empty();
            if no_hooks && !weapon_model {
                continue;
            }
            let filter = if no_hooks {
                EmitterFilter::HooklessWeapon
            } else {
                EmitterFilter::Paperdoll
            };
            let mut effect = spawn_effect(
                &mut commands,
                &mut assets.meshes,
                asset,
                owner,
                &owner_hooks,
                level_root,
                Some(filter),
                scale,
                assets.settings.as_deref(),
            );
            effect.follows = (!crust_attached).then_some(effect.asset.row.fixed_orientation);
            if crust_attached {
                bind_effect_root(&mut commands, &effect, &children, &physics.names, level_root);
            }
            // `AttachToObjectNode` (0x0054D860) calls `BindEmittersToPhysics` (0x0054DD80 -> 0x0054B760), binding
            // both crust-hook bones (`effect.bones`) and owner physics shapes (`effect.shapes`).
            if !no_hooks {
                bind_emitter_attachments(
                    &mut effect,
                    &install.0,
                    &owner_hooks,
                    weapon_model,
                    &children,
                    &objects,
                    &physics,
                );
            }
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
