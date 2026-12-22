//! Start scene, object, and location effects from loaded models and frame plans.
use super::OwnerParts;
use super::bindings::bind_emitter_attachments;
use super::hooks::{bind_effect_root, collect_effect_hooks};
use super::spawn::{EmitterFilter, spawn_effect};
use super::{EffectPlan, PictureStart};
use crate::creature::model_parts::EffectHooks;
use crate::render::vfx::asset::{EffectLibrary, EffectMeshMode};
use crate::render::vfx::materials::{VfxAssets, VfxMaterial};
use crate::render::vfx::playing::{VisualEffect, end, fitted_duration, kept_life_of, spawn_visual, stop};
use crate::scripting::Draws;
use crate::vector::ToGlam;
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::prelude::*;
use paragon_core::rendering::visual_effect::ending::{EffectObjects, Ending};

/// An effect's model played on an object by its name, not a row: a projectile's look (prj_base's
/// ModelName, the engine's projectile object with that model). Held while its object lasts: it
/// starts at its duration (the launch plays anim 501, 0x007E80E0), which loops, and it ends with
/// its object.
#[derive(Component, Clone, Debug)]
pub struct ModelEffect(pub String);

/// A visual effects row the engine itself places on an object, no script's effect behind it: a projectile's crust
/// effect (+0x4AC), which its start places on it (`CProjectile::AttachToHoldNode` 0x007E6F70: `VfxManager::Get` and
/// `Place` from 0x007E7062, the params the row, the projectile's id as owner and a scale of 1, `FLD1` at 0x007E706E;
/// the effect kept at +0x480). It plays from its first phase as any placed effect (`FinishPlacement` 0x0079D9F0) and is
/// stopped with its owner.
#[derive(Component, Clone, Copy, Debug)]
pub struct PlacedEffect(pub i64);

/// A model placed by a room (its `.rml`'s model list), any whose hierarchy has emitters, as the engine's loop has no
/// filter on the model's kind: the flames of a candle or a statue's bowl (`fxe_fire_cnd_p`, `fxe_fire_small_p`).
/// `scale` is the record's.
#[derive(Component, Clone, Debug)]
#[component(storage = "SparseSet")]
pub struct RoomEffect {
    pub model: String,
    pub scale: f32,
    /// The record's user params (EnvModelUserParamList): an emitter that names one has its material's
    /// mml_vUserColorMultiplier set to its value (0x005413E0,
    /// `paragon_core::physics::object_node::set_user_parameters`).
    pub params: Vec<(String, [f32; 4])>,
    /// Its EnvModelCutAwayOverride is 2: the slot 0x148 call (0x00546650) set its owner's Object flag bit 8 (+0x258),
    /// so the area's cutoff writes its emitters' opacity (+0x4E0; DAOLib dev/CAMERA.md, "Object flag 8").
    pub cut_away: bool,
}

/// A cutscene actor's bare model (`.mmh`) whose hierarchy has VFX/light parts (`nemt` emitters, `nplt` lights,
/// VFX meshes, or a remote material). Removed from the actor entity once [`start_effects`] spawns its
/// [`VisualEffect`]; when `crust_target` is set, waits until the target figure is drawn/redressed so crust hooks
/// and character materials are ready.
#[derive(Component, Clone, Debug)]
#[component(storage = "SparseSet")]
pub struct CutsceneEffect {
    pub model: String,
    pub scale: f32,
    pub crust_target: Option<Entity>,
}

/// The place of a visual effect held by an area, applied at a location (Engine_ApplyEffectAtLocation), or of an
/// area of effect's visual: the area's slot 0x3C (`CCArea::vfunction16`, its call to 0x0079F540 at 0x0067AB96) makes it
/// with the effect's vector 0 and 1, and its slot 0x40 (`CCArea::vfunction17`) hands both to `VfxManager::Place`,
/// whose maker (0x0079E8A0) sets the effect's position (0x007E9A10) and its orientation (slot 0x1C0). The script
/// world keeps the orientation as a facing, turned about z as an object's is.
#[derive(Component)]
pub struct LocationAnchor;

/// Spawns a [`LocationAnchor`] under `level_root` at `(translation, rotation)`.
pub(crate) fn spawn_location_anchor(
    commands: &mut Commands,
    name: String,
    translation: Vec3,
    rotation: Quat,
    level_root: Entity,
) -> Entity {
    commands
        .spawn((
            Name::new(name),
            LocationAnchor,
            Transform::from_translation(translation).with_rotation(rotation),
            Visibility::default(),
            ChildOf(level_root),
        ))
        .id()
}

fn apply_effect_plan(
    commands: &mut Commands,
    (install, definitions): (&paragon_assets::Index, &paragon_assets::Materials),
    (library, assets): (&mut ResMut<EffectLibrary>, &mut VfxAssets),
    (objects, children, hooks, physics): (
        &Query<(), With<Draws>>,
        &Query<&Children>,
        &Query<EffectHooks>,
        &OwnerParts,
    ),
    playing: &mut Query<(Entity, &mut VisualEffect)>,
    owner_hooks: &mut Vec<(u8, Entity)>,
    (level_root, plan): (Entity, EffectPlan),
) {
    let area = plan.area;
    let ended: Vec<Entity> = plan.ends.iter().map(|&(entity, _)| entity).collect();
    for (entity, ending) in plan.ends {
        match ending {
            Ending::Destroy => end(commands, entity),
            Ending::Stop => {
                if let Ok((_, mut effect)) = playing.get_mut(entity)
                    && !effect.life.is_stopping()
                {
                    effect.removed = true;
                    stop(commands, entity, &mut effect);
                }
            }
        }
    }
    if !plan.rebuilt_owners.is_empty() {
        for (entity, mut effect) in playing.iter_mut() {
            if ended.contains(&entity) || effect.asset.row.crust || !plan.rebuilt_owners.contains(&effect.owner) {
                continue;
            }
            bind_emitter_attachments(&mut effect, install, &[], false, children, objects, physics);
        }
    }
    for PictureStart {
        object,
        id,
        play_once,
        row,
        place,
        look: look_of,
        drawn,
        appearance,
        wearer,
        weapon_model,
        resume_duration,
    } in plan.starts
    {
        let at_location = object == area && place.is_some();
        if !at_location && drawn.is_none() {
            continue;
        }
        let size = library.appearance_size(install, appearance);
        // `VfxManager::LoadAndPlace` calls `LoadFromRow` here (CALL 0x0079DBF0).
        let Some((asset, ratio)) = library.effect_tinted(install, definitions, assets, row, size, look_of.tint) else {
            continue;
        };
        // `LoadFromRow` (0x007EA550) scales the visual by the params' scale times the owner's size ratio (FMUL at
        // 0x007EAA4E, then `VfxObject::SetScale`, CALL 0x007EAA5F).
        let scale = look_of.scale * ratio;
        // A crust row applied at a location draws nothing (DAOLib EFFECTS.md, "A crust row at a location draws
        // nothing", #225): `LoadFromRow` 0x007EA853 fails a CrustEffect row with no crust target.
        let crust_target = (!at_location).then_some(object);
        if asset.row.crust && crust_target.is_none() {
            continue;
        }
        let owner_scene = drawn.map(|_| level_root);
        let Some(level_root) = paragon_core::rendering::visual_effect::placement::add_effect_to_scene(
            Some(level_root),
            asset.row.crust.then_some(owner_scene),
            (!at_location).then_some(owner_scene),
        ) else {
            continue;
        };
        let anchor = at_location.then(|| {
            let (at, facing) = place.unwrap_or_default();
            spawn_location_anchor(
                commands,
                format!("vfx {row} at a location"),
                at.glam(),
                Quat::from_rotation_z(facing.to_radians()),
                level_root,
            )
        });
        let Some(owner) = anchor.or(drawn) else {
            continue;
        };
        owner_hooks.clear();
        if asset.row.crust {
            collect_effect_hooks(owner_hooks, owner, children, hooks, &physics.weapon_holders);
        }
        // A crust row is made only on an owner with crust hooks (0x00579EB0): a weapon model without one keeps its
        // remote material and no particles.
        let no_hooks = asset.row.crust && owner_hooks.is_empty();
        if no_hooks && !weapon_model {
            continue;
        }
        let crust = asset.row.crust;
        let crust_attached = crate::render::vfx::remote::crust_attached(&asset);
        let mut effect = spawn_effect(
            commands,
            &mut assets.meshes,
            asset,
            owner,
            owner_hooks,
            level_root,
            no_hooks.then_some(EmitterFilter::HooklessWeapon),
            scale,
            assets.settings.as_deref(),
        );
        effect.key = id.map(|id| (object, id));
        let model = if at_location { None } else { wearer.or(Some(object)) };
        effect.objects = EffectObjects::create(object, crust, model);
        effect.follows = (!at_location && !crust_attached).then_some(effect.asset.row.fixed_orientation);
        if crust_attached {
            bind_effect_root(commands, &effect, children, &physics.names, level_root);
        }
        if !no_hooks {
            bind_emitter_attachments(
                &mut effect,
                install,
                owner_hooks,
                weapon_model,
                children,
                objects,
                physics,
            );
            if !effect.shapes.is_empty() {
                debug!(
                    "vfx {row} on {object}: {} shapes bound (weapon_model {weapon_model})",
                    effect.shapes.len()
                );
            }
        }
        effect.anchor = anchor;
        if resume_duration {
            effect.life.resume_duration();
            effect.weight = 1.0;
        }
        // FitDurationToVisual (0x0079FA70): a one-shot has its own timer even if it also has a keyed stop.
        if play_once {
            effect.stop_after = fitted_duration(&effect.asset, 1, 0.0).map(|(_, seconds)| seconds);
        }
        debug!("vfx {row} started on {object} (at a location: {at_location})");
        spawn_visual(commands, Name::new(format!("vfx {row} on {object}")), effect);
    }
}

/// Starts each visual effect the script world keeps on an object drawn, and the instant ones it handed over; stops each
/// whose effect is gone from its holder (death takes a crust: effects.rs). What the rules told is taken by
/// [`super::take_effect_orders`] and read over the rules by [`super::plan_effects`]; here the pictures are made and ended.
pub(crate) fn start_effects(
    In(plan): In<Option<EffectPlan>>,
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    objects: Query<(), With<Draws>>,
    children: Query<&Children>,
    hooks: Query<EffectHooks>,
    physics: OwnerParts,
    roots: Query<Entity, With<LevelRoot>>,
    mut playing: Query<(Entity, &mut VisualEffect)>,
    mut owner_hooks: Local<Vec<(u8, Entity)>>,
    (models, room_models, placed_rows, cutscene_models): (
        Query<(Entity, &ModelEffect), Added<ModelEffect>>,
        Query<(Entity, &RoomEffect), Added<RoomEffect>>,
        Query<(Entity, &PlacedEffect), Added<PlacedEffect>>,
        Query<(Entity, &CutsceneEffect)>,
    ),
    (figures, redresses): (
        Query<&crate::conversation::cutscene::Figure>,
        Query<(), With<crate::world::level::redraw::Redress>>,
    ),
) {
    let Ok(level_root) = roots.single() else { return };
    // The room's effect models (the candles' and statue bowls' fires) and model effects.
    let model_effects = room_models
        .iter()
        .map(|(owner, room)| (owner, room.model.as_str(), Some(room)))
        .chain(models.iter().map(|(owner, model)| (owner, model.0.as_str(), None)));
    for (owner, model, room) in model_effects {
        let mesh_mode = if room.is_some() {
            EffectMeshMode::None
        } else {
            EffectMeshMode::VfxOnly
        };
        let Some(asset) = library.model_effect(&install.0, &definitions.0, &mut assets, model, mesh_mode) else {
            continue;
        };
        if room.is_some() && !asset.effect.items.iter().any(|i| i.emitter.is_some()) {
            continue;
        }
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &[],
            level_root,
            None,
            1.0,
            assets.settings.as_deref(),
        );
        if let Some(room) = room {
            effect.scale = room.scale;
            effect.cut_away = room.cut_away;
            for sim in &effect.emitters {
                let (Some(emitter), Some(Some(material @ VfxMaterial::Sprite { sprite: base, .. }))) = (
                    effect.asset.effect.items[sim.item()].emitter.as_ref(),
                    effect.asset.materials.get(sim.item()),
                ) else {
                    continue;
                };
                let Some(value) = paragon_core::physics::object_node::set_user_parameters(
                    &emitter.user_param_name,
                    true,
                    &room.params,
                ) else {
                    continue;
                };
                if let VfxMaterial::Sprite { sprite: handle, .. } =
                    library.with_user_colour(&mut assets, material, Vec4::from_array(*value))
                    && handle != *base
                {
                    commands.entity(sim.mesh_entity).insert(MeshMaterial3d(handle));
                }
            }
        }
        effect.life = kept_life_of(&effect.asset);
        spawn_visual(&mut commands, Name::new(format!("vfx {model} on {owner}")), effect);
    }
    // Cutscene bare models with VFX/light parts (`fx*`, `vfx_height_fog_p`, `base_light`, etc.).
    for (actor, cut) in &cutscene_models {
        if let Some(target) = cut.crust_target
            && (figures.get(target).is_ok_and(|f| !f.drawn) || redresses.contains(target))
        {
            continue;
        }
        commands.entity(actor).remove::<CutsceneEffect>();
        let crust = cut.crust_target.is_some();
        let Some(asset) = library.cutscene_effect(&install.0, &definitions.0, &mut assets, &cut.model, crust) else {
            continue;
        };
        let owner = cut.crust_target.unwrap_or(actor);
        owner_hooks.clear();
        if crust {
            collect_effect_hooks(&mut owner_hooks, owner, &children, &hooks, &physics.weapon_holders);
        }
        // For standalone cutscene actors, `actor` already carries `Transform::scale = Vec3::splat(cut.scale)`
        // (from `draw_figures`), so keep `effect.root` local scale at 1.0 and pass `cut.scale` to particle sizing.
        // For crust actors, nodes hang under the target creature's hooks, so apply `cut.scale` on the effect root/hooks.
        let spawn_scale = if crust { cut.scale } else { 1.0 };
        let crust_attached = crust && crate::render::vfx::remote::crust_attached(&asset);
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &owner_hooks,
            level_root,
            None,
            spawn_scale,
            assets.settings.as_deref(),
        );
        effect.scale = cut.scale;
        effect.cutscene_actor = Some(actor);
        if crust_attached {
            bind_effect_root(&mut commands, &effect, &children, &physics.names, level_root);
        }
        if crust {
            bind_emitter_attachments(
                &mut effect,
                &install.0,
                &owner_hooks,
                false,
                &children,
                &objects,
                &physics,
            );
        }
        spawn_visual(
            &mut commands,
            Name::new(format!("cutscene vfx {} on {actor}", cut.model)),
            effect,
        );
    }
    // The rows the engine places on an object itself (a projectile's crust effect).
    for (owner, placed) in &placed_rows {
        let Some((asset, ratio)) = library.effect(&install.0, &definitions.0, &mut assets, placed.0, 0.0) else {
            continue;
        };
        owner_hooks.clear();
        if asset.row.crust {
            collect_effect_hooks(&mut owner_hooks, owner, &children, &hooks, &physics.weapon_holders);
        }
        if asset.row.crust && owner_hooks.is_empty() {
            continue;
        }
        let crust_attached = crate::render::vfx::remote::crust_attached(&asset);
        let fixed_orientation = asset.row.fixed_orientation;
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            owner,
            &owner_hooks,
            level_root,
            None,
            ratio,
            assets.settings.as_deref(),
        );
        effect.follows = (!crust_attached).then_some(fixed_orientation);
        if crust_attached {
            bind_effect_root(&mut commands, &effect, &children, &physics.names, level_root);
        }
        bind_emitter_attachments(
            &mut effect,
            &install.0,
            &owner_hooks,
            false,
            &children,
            &objects,
            &physics,
        );
        spawn_visual(&mut commands, Name::new(format!("vfx {} on {owner}", placed.0)), effect);
    }
    if let Some(plan) = plan {
        apply_effect_plan(
            &mut commands,
            (&install.0, &definitions.0),
            (&mut library, &mut assets),
            (&objects, &children, &hooks, &physics),
            &mut playing,
            &mut owner_hooks,
            (level_root, plan),
        );
    }
}
